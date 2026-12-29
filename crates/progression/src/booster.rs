//! 14-card 30-minute booster packs, pity timers, anti-idle active play timer,
//! near-exhaustion re-weighting, empty-tier rollover, and 10-year supply math.

use crate::collection::{CardInstance, DeviceCollection};
use fcg_core::card::{CardDatabase, Rarity};
use fcg_core::rng::GameRng;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Spec constants for the 30-minute, 14-card booster cadence.
pub const SECONDS_PER_BOOSTER: u64 = 30 * 60; // 1,800 seconds
pub const CARDS_PER_BOOSTER: usize = 14;
pub const IDLE_PROMPT_SECS: u64 = 90;
pub const IDLE_PAUSE_SECS: u64 = 120;

/// Tracks active play time across sessions using monotonic deltas (tamper-resistant).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivePlayTimer {
    pub accumulated_secs: u64,
    pub current_match_secs: u64,
    pub idle_secs: u64,
    pub pending_boosters: u32,
}

impl ActivePlayTimer {
    /// Record elapsed monotonic seconds during active play.
    /// Automatically pauses credit once `idle_secs >= 120` until `record_action()` is called.
    pub fn tick_active(&mut self, delta_secs: u64) {
        if self.idle_secs >= IDLE_PAUSE_SECS {
            return;
        }
        let allowable = (IDLE_PAUSE_SECS - self.idle_secs).min(delta_secs);
        self.current_match_secs = self.current_match_secs.saturating_add(allowable);
        self.idle_secs = self.idle_secs.saturating_add(delta_secs);
    }

    pub fn needs_idle_prompt(&self) -> bool {
        self.idle_secs >= IDLE_PROMPT_SECS && self.idle_secs < IDLE_PAUSE_SECS
    }

    pub fn record_action(&mut self) {
        self.idle_secs = 0;
    }

    /// Commit or forfeit the current match's timer credit when a match ends.
    /// Per spec: conceding before round 3 forfeits that match's timer credit.
    pub fn finish_match(&mut self, round_reached: u32, conceded: bool) -> u32 {
        let mut earned = 0;
        if !(conceded && round_reached < 3) {
            // Loaded timers may be damaged. Never loop once per pack or
            // convert an impossible elapsed time into billions of rewards.
            let total = self
                .accumulated_secs
                .saturating_add(self.current_match_secs);
            earned = u32::try_from(total / SECONDS_PER_BOOSTER)
                .unwrap_or(0)
                .min(u32::MAX - self.pending_boosters);
            self.accumulated_secs = total % SECONDS_PER_BOOSTER;
            self.pending_boosters += earned;
        }
        self.current_match_secs = 0;
        self.idle_secs = 0;
        earned
    }
}

/// Pity timer state for a given set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PityState {
    pub packs_without_renowned_plus: u32,
    pub packs_without_crown: u32,
}

/// Outcome of opening a 14-card booster pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoosterOutcome {
    Opened {
        cards: Vec<CardInstance>,
    },
    SetExhausted {
        bonus_xp: u32,
        cosmetic_shards: u32,
    },
    /// Remaining supply exists, but every available card is at its ownership cap.
    OwnershipFull,
}

/// Pre-bucketed card IDs by rarity tier for fast booster sampling.
pub struct RarityBuckets {
    pub folk: Vec<String>,
    pub choice: Vec<String>,
    pub renowned: Vec<String>,
    pub crown: Vec<String>,
}

impl RarityBuckets {
    pub fn from_db(db: &CardDatabase) -> Self {
        let mut b = Self {
            folk: Vec::new(),
            choice: Vec::new(),
            renowned: Vec::new(),
            crown: Vec::new(),
        };
        for c in db.all() {
            match c.rarity {
                Rarity::Folk => b.folk.push(c.id.clone()),
                Rarity::Choice => b.choice.push(c.id.clone()),
                Rarity::Renowned => b.renowned.push(c.id.clone()),
                Rarity::Crown => b.crown.push(c.id.clone()),
                Rarity::Basic => {}
            }
        }
        b
    }

    pub fn ids(&self, rarity: Rarity) -> &[String] {
        match rarity {
            Rarity::Folk => &self.folk,
            Rarity::Choice => &self.choice,
            Rarity::Renowned => &self.renowned,
            Rarity::Crown => &self.crown,
            Rarity::Basic => &[],
        }
    }
}

/// Open one 14-card booster pack for `set_id`, strictly respecting per-device mint caps,
/// pity timers, near-exhaustion preference for cards with < 3 owned copies, and tier rollover.
pub fn open_booster(
    db: &CardDatabase,
    collection: &mut DeviceCollection,
    pity: &mut PityState,
    set_id: &str,
    rng: &mut GameRng,
) -> BoosterOutcome {
    let buckets = RarityBuckets::from_db(db);
    open_booster_with_buckets(db, &buckets, collection, pity, set_id, rng)
}

pub fn open_booster_with_buckets(
    db: &CardDatabase,
    buckets: &RarityBuckets,
    collection: &mut DeviceCollection,
    pity: &mut PityState,
    set_id: &str,
    rng: &mut GameRng,
) -> BoosterOutcome {
    if collection.remaining_set_supply(db, set_id) == 0 {
        return BoosterOutcome::SetExhausted {
            bonus_xp: 250,
            cosmetic_shards: 50,
        };
    }

    let mut pool = RewardPool::new(db, buckets, collection, set_id);
    let mut slot_rarities = Vec::with_capacity(CARDS_PER_BOOSTER);
    for _ in 0..9 {
        slot_rarities.push(Rarity::Folk);
    }
    for _ in 0..3 {
        slot_rarities.push(Rarity::Choice);
    }
    slot_rarities.push(if rng.next_f64() < 0.75 {
        Rarity::Choice
    } else {
        Rarity::Renowned
    });
    slot_rarities.push(if pity.packs_without_crown >= 19 || rng.next_f64() < 0.15 {
        Rarity::Crown
    } else {
        Rarity::Renowned
    });

    let mut pulled = Vec::with_capacity(CARDS_PER_BOOSTER);
    let mut got_renowned_plus = false;
    let mut got_crown = false;

    for target_rarity in slot_rarities {
        let Some((actual_rarity, card_id)) = pool.draw(target_rarity, rng) else {
            break;
        };
        if let Ok(inst) = collection.mint_card(db, set_id, card_id) {
            got_crown |= actual_rarity == Rarity::Crown;
            got_renowned_plus |= actual_rarity >= Rarity::Renowned;
            pulled.push(inst);
        }
    }

    if pulled.is_empty() {
        return BoosterOutcome::OwnershipFull;
    }

    if got_renowned_plus {
        pity.packs_without_renowned_plus = 0;
    } else {
        pity.packs_without_renowned_plus += 1;
    }
    if got_crown {
        pity.packs_without_crown = 0;
    } else {
        pity.packs_without_crown += 1;
    }

    BoosterOutcome::Opened { cards: pulled }
}

/// A pack draws without replacement. Count ownership once instead of scanning
/// a potentially 100,000-card collection for every candidate in every slot.
struct RewardPool<'a> {
    tiers: [Vec<(&'a str, usize, bool)>; 4],
}

impl<'a> RewardPool<'a> {
    const ORDER: [Rarity; 4] = [
        Rarity::Folk,
        Rarity::Choice,
        Rarity::Renowned,
        Rarity::Crown,
    ];

    fn new(
        db: &CardDatabase,
        buckets: &'a RarityBuckets,
        collection: &DeviceCollection,
        set_id: &str,
    ) -> Self {
        let mut owned = HashMap::new();
        for card in &collection.owned {
            *owned.entry(card.card_id.as_str()).or_insert(0u32) += 1;
        }
        let tiers = Self::ORDER.map(|rarity| {
            buckets
                .ids(rarity)
                .iter()
                .filter_map(|id| {
                    let card = db.get(id)?;
                    let count = owned.get(id.as_str()).copied().unwrap_or(0);
                    let remaining = collection.remaining_mint_supply(db, set_id, id);
                    if remaining == 0 || card.ownership_cap.is_some_and(|cap| count >= cap) {
                        return None;
                    }
                    Some((id.as_str(), remaining as usize, count < 3))
                })
                .collect()
        });
        Self { tiers }
    }

    fn draw(&mut self, desired: Rarity, rng: &mut GameRng) -> Option<(Rarity, &'a str)> {
        let idx = Self::ORDER.iter().position(|&r| r == desired)?;
        // Upgrade exhausted tiers first, then downgrade if no higher tier is available.
        let tier = (idx..self.tiers.len())
            .chain((0..idx).rev())
            .find(|&i| !self.tiers[i].is_empty())?;
        let cards = &mut self.tiers[tier];
        let prefer_missing = cards.iter().any(|&(_, _, missing)| missing);
        let mut eligible = cards
            .iter()
            .enumerate()
            .filter(|(_, (_, _, missing))| !prefer_missing || *missing);
        let total = eligible.clone().map(|(_, (_, weight, _))| *weight).sum();
        let mut roll = rng.gen_range(total);
        let (index, _) = eligible.find(|(_, (_, weight, _))| {
            if roll < *weight {
                return true;
            }
            roll -= *weight;
            false
        })?;
        Some((Self::ORDER[tier], cards.swap_remove(index).0))
    }
}

/// Campaign and level rewards obey the same supply, ownership and rollover rules as packs.
pub fn mint_reward(
    db: &CardDatabase,
    collection: &mut DeviceCollection,
    set_id: &str,
    rarity: Rarity,
    rng: &mut GameRng,
) -> Option<CardInstance> {
    let buckets = RarityBuckets::from_db(db);
    let mut pool = RewardPool::new(db, &buckets, collection, set_id);
    let (_, card_id) = pool.draw(rarity, rng)?;
    collection.mint_card(db, set_id, card_id).ok()
}

/// Result of simulating the 10-year supply economy at a given daily play rate.
#[derive(Debug, Clone)]
pub struct SupplySimulationReport {
    pub total_non_basic_supply: u64,
    pub total_boosters_opened: u64,
    pub play_boosters_needed: u64,
    pub years_to_exhaustion: f64,
}

/// Fast, exact card-by-card simulation of exhausting an entire 1,000-card set
/// (including 32 one-time boosters, 120 direct cards, pity timers, and empty-tier rollover).
pub fn simulate_set_exhaustion(
    db: &CardDatabase,
    hours_per_day: f64,
    seed: u64,
) -> SupplySimulationReport {
    let mut rng = GameRng::new(seed);
    let mut remaining: [Vec<u32>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    let mut total_supply = 0u64;

    for c in db.all() {
        if let Some(cap) = c.supply_cap {
            let tier = match c.rarity {
                Rarity::Folk => 0,
                Rarity::Choice => 1,
                Rarity::Renowned => 2,
                Rarity::Crown => 3,
                Rarity::Basic => continue,
            };
            remaining[tier].push(cap);
            total_supply += cap as u64;
        }
    }

    let mut tier_totals: [u64; 4] = [
        remaining[0].iter().map(|&x| x as u64).sum(),
        remaining[1].iter().map(|&x| x as u64).sum(),
        remaining[2].iter().map(|&x| x as u64).sum(),
        remaining[3].iter().map(|&x| x as u64).sum(),
    ];

    let mut pull_from_tier = |desired: usize, rng: &mut GameRng| -> Option<usize> {
        let chosen = if tier_totals[desired] > 0 {
            Some(desired)
        } else {
            tier_totals
                .iter()
                .enumerate()
                .skip(desired + 1)
                .find(|(_, &tot)| tot > 0)
                .map(|(t, _)| t)
                .or_else(|| {
                    tier_totals[..desired]
                        .iter()
                        .enumerate()
                        .rev()
                        .find(|(_, &tot)| tot > 0)
                        .map(|(t, _)| t)
                })
        };
        let t = chosen?;
        let bucket = &mut remaining[t];
        let mut idx = rng.gen_range(bucket.len());
        while bucket[idx] == 0 {
            idx = (idx + 1) % bucket.len();
        }
        bucket[idx] -= 1;
        if bucket[idx] == 0 {
            bucket.swap_remove(idx);
        }
        tier_totals[t] -= 1;
        Some(t)
    };

    // 1. Grant 120 one-time direct cards (74 Folk, 30 Choice, 14 Renowned, 2 Crown)
    for (tier, count) in [(0usize, 74), (1, 30), (2, 14), (3, 2)] {
        for _ in 0..count {
            let _ = pull_from_tier(tier, &mut rng);
        }
    }

    // 2. Open 14-card boosters with exact slot odds & Crown pity timer until completely dry
    let mut total_boosters = 0u64;
    let mut packs_without_crown = 0u32;
    loop {
        let mut got_crown = false;
        let mut pulled_any = false;
        for _ in 0..9 {
            if let Some(t) = pull_from_tier(0, &mut rng) {
                pulled_any = true;
                if t == 3 {
                    got_crown = true;
                }
            }
        }
        for _ in 0..3 {
            if let Some(t) = pull_from_tier(1, &mut rng) {
                pulled_any = true;
                if t == 3 {
                    got_crown = true;
                }
            }
        }
        let s13 = if rng.next_f64() < 0.75 { 1 } else { 2 };
        if let Some(t) = pull_from_tier(s13, &mut rng) {
            pulled_any = true;
            if t == 3 {
                got_crown = true;
            }
        }
        let s14 = if packs_without_crown >= 19 || rng.next_f64() < 0.15 {
            3
        } else {
            2
        };
        if let Some(t) = pull_from_tier(s14, &mut rng) {
            pulled_any = true;
            if t == 3 {
                got_crown = true;
            }
        }
        if !pulled_any {
            break;
        }
        total_boosters += 1;
        if got_crown {
            packs_without_crown = 0;
        } else {
            packs_without_crown += 1;
        }
    }

    let one_time_boosters = db.supply_economy.one_time_boosters as u64;
    let play_boosters = total_boosters.saturating_sub(one_time_boosters);
    let packs_per_day = (hours_per_day * 60.0) / (db.supply_economy.minutes_per_booster as f64);
    let packs_per_year = packs_per_day * 365.25;
    let years = play_boosters as f64 / packs_per_year;

    SupplySimulationReport {
        total_non_basic_supply: total_supply,
        total_boosters_opened: total_boosters,
        play_boosters_needed: play_boosters,
        years_to_exhaustion: years,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn damaged_timer_counters_cannot_overflow_or_stall_match_completion() {
        let mut timer = ActivePlayTimer {
            accumulated_secs: 60,
            current_match_secs: u64::MAX,
            pending_boosters: u32::MAX - 1,
            ..Default::default()
        };
        timer.tick_active(1);
        assert_eq!(timer.finish_match(3, false), 0);
        assert_eq!(timer.pending_boosters, u32::MAX - 1);
        assert_eq!(timer.current_match_secs, 0);
        assert!(timer.accumulated_secs < SECONDS_PER_BOOSTER);

        timer.current_match_secs = 2 * SECONDS_PER_BOOSTER;
        assert_eq!(timer.finish_match(3, false), 1);
        assert_eq!(timer.pending_boosters, u32::MAX);
    }

    #[test]
    fn packs_have_distinct_non_basics_and_skip_cards_at_the_ownership_cap() {
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap();
        let mut collection = DeviceCollection::new("fixture");
        let mut pity = PityState::default();
        let mut rng = GameRng::new(1);
        let card = db.get("0001").unwrap();
        let instance = collection.mint_card(&db, "base", &card.id).unwrap();
        for index in 1..card.ownership_cap.unwrap() {
            let mut traded = instance.clone();
            traded.serial = format!("foreign-{index}");
            collection.receive_from_trade(&db, traded).unwrap();
        }

        // The sole available Folk ID is owned up to its cap, so all nine Folk
        // slots should roll up to Choice, yielding a full pack of unique cards.
        let mut buckets = RarityBuckets::from_db(&db);
        buckets.folk = vec![card.id.clone()];
        for _ in 0..10 {
            let outcome = open_booster_with_buckets(
                &db,
                &buckets,
                &mut collection,
                &mut pity,
                "base",
                &mut rng,
            );
            let BoosterOutcome::Opened { cards } = outcome else {
                panic!("pack should open");
            };
            let ids: HashSet<_> = cards.iter().map(|c| &c.card_id).collect();
            assert_eq!(ids.len(), CARDS_PER_BOOSTER);
            assert!(ids
                .into_iter()
                .all(|id| db.get(id).unwrap().rarity >= Rarity::Choice));
        }
        let before = pity.clone();
        buckets.choice.clear();
        buckets.renowned.clear();
        buckets.crown.clear();
        assert_eq!(
            open_booster_with_buckets(&db, &buckets, &mut collection, &mut pity, "base", &mut rng),
            BoosterOutcome::OwnershipFull
        );
        assert_eq!(pity, before);
        assert_eq!(collection.minted_count("base", &card.id), 1);
    }

    #[test]
    fn prefer_missing_cards_and_weight_by_remaining_supply() {
        let mut rng = GameRng::new(337);
        let mut common = 0;
        for _ in 0..1000 {
            let mut pool = RewardPool {
                tiers: [
                    vec![("one", 1, true), ("nine", 9, true), ("owned", 200, false)],
                    vec![],
                    vec![],
                    vec![],
                ],
            };
            let first = pool.draw(Rarity::Folk, &mut rng).unwrap().1;
            common += usize::from(first == "nine");
            let second = pool.draw(Rarity::Folk, &mut rng).unwrap().1;
            assert_ne!(first, second);
            assert_eq!(pool.draw(Rarity::Folk, &mut rng).unwrap().1, "owned");
            assert!(pool.draw(Rarity::Folk, &mut rng).is_none());
        }
        assert!((850..=950).contains(&common));
    }
}
