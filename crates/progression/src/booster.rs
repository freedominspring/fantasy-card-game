//! 14-card 30-minute booster packs, pity timers, anti-idle active play timer,
//! near-exhaustion re-weighting, empty-tier rollover, and 10-year supply math.

use crate::collection::{CardInstance, DeviceCollection};
use fcg_core::card::{CardDatabase, Rarity};
use fcg_core::rng::GameRng;
use serde::{Deserialize, Serialize};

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
        self.current_match_secs += allowable;
        self.idle_secs += delta_secs;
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
            self.accumulated_secs += self.current_match_secs;
            while self.accumulated_secs >= SECONDS_PER_BOOSTER {
                self.accumulated_secs -= SECONDS_PER_BOOSTER;
                self.pending_boosters += 1;
                earned += 1;
            }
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
    Opened { cards: Vec<CardInstance> },
    SetExhausted { bonus_xp: u32, cosmetic_shards: u32 },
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
        let Some(actual_rarity) =
            pick_available_rarity(db, buckets, collection, set_id, target_rarity)
        else {
            break;
        };
        let Some(card_id) =
            sample_card_in_tier(db, buckets, collection, set_id, actual_rarity, rng)
        else {
            break;
        };
        if let Ok(inst) = collection.mint_card(db, set_id, &card_id) {
            if actual_rarity == Rarity::Crown {
                got_crown = true;
                got_renowned_plus = true;
            } else if actual_rarity == Rarity::Renowned {
                got_renowned_plus = true;
            }
            pulled.push(inst);
        }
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

fn pick_available_rarity(
    db: &CardDatabase,
    buckets: &RarityBuckets,
    collection: &DeviceCollection,
    set_id: &str,
    desired: Rarity,
) -> Option<Rarity> {
    let order = [
        Rarity::Folk,
        Rarity::Choice,
        Rarity::Renowned,
        Rarity::Crown,
    ];
    let idx = order.iter().position(|&r| r == desired)?;

    let has_supply = |r: Rarity| {
        buckets
            .ids(r)
            .iter()
            .any(|id| collection.remaining_mint_supply(db, set_id, id) > 0)
    };

    if has_supply(desired) {
        return Some(desired);
    }
    for &r in &order[idx + 1..] {
        if has_supply(r) {
            return Some(r);
        }
    }
    order[..idx].iter().rev().find(|&&r| has_supply(r)).copied()
}

fn sample_card_in_tier(
    db: &CardDatabase,
    buckets: &RarityBuckets,
    collection: &DeviceCollection,
    set_id: &str,
    rarity: Rarity,
    rng: &mut GameRng,
) -> Option<String> {
    let mut below_three: Vec<&str> = Vec::new();
    let mut all_available: Vec<&str> = Vec::new();

    for id in buckets.ids(rarity) {
        if collection.remaining_mint_supply(db, set_id, id) > 0 {
            all_available.push(id.as_str());
            if collection.owned_count(id) < 3 {
                below_three.push(id.as_str());
            }
        }
    }

    let pool = if !below_three.is_empty() {
        &below_three
    } else {
        &all_available
    };
    if pool.is_empty() {
        return None;
    }
    Some(pool[rng.gen_range(pool.len())].to_string())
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
