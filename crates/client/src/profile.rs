//! Persistent local player profile: randomized first-install starter deck, collection,
//! per-card supply caps, 30-minute booster timer, campaign XP/levels, deck builder, and trade ledger.

use fcg_core::card::{CardDatabase, CardDef};
use fcg_core::deck::validate_deck;
use fcg_core::rng::GameRng;
use fcg_progression::booster::{open_booster, ActivePlayTimer, BoosterOutcome, PityState};
use fcg_progression::campaign::PlayerProgress;
use fcg_progression::collection::{CardInstance, DeviceCollection};
use fcg_progression::starter::generate_starter_deck;
use fcg_progression::trade::TradeLedger;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const BASE_SET_ID: &str = "base-01";
pub const BOOSTER_INTERVAL_SECS: u64 = 1_800;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerProfile {
    pub device_id: String,
    pub display_name: String,
    pub first_install_seed: u64,
    pub collection: DeviceCollection,
    pub progress: PlayerProgress,
    pub play_timer: ActivePlayTimer,
    pub pity: PityState,
    pub trade_ledger: TradeLedger,
    pub active_deck: Vec<String>,
    /// Set once the new-player tutorial has been closed.
    #[serde(default)]
    pub tutorial_seen: bool,
}

impl PlayerProfile {
    /// Create a brand-new install profile with a randomized, legal, balanced 40-card starter deck.
    pub fn new_fresh_install(db: &CardDatabase, seed: u64) -> Self {
        let device_id = format!("fcg-{:016x}", seed);
        let mut collection = DeviceCollection::new(&device_id);
        let starter = generate_starter_deck(db, &mut collection, BASE_SET_ID, seed)
            .expect("fresh install starter deck must generate cleanly");
        Self {
            device_id,
            display_name: "Player".to_string(),
            first_install_seed: seed,
            collection,
            progress: PlayerProgress::default(),
            play_timer: ActivePlayTimer::default(),
            pity: PityState::default(),
            trade_ledger: TradeLedger::default(),
            active_deck: starter.card_ids,
            tutorial_seen: false,
        }
    }

    /// Load from disk if present; otherwise create a randomized fresh-install profile and save it.
    pub fn load_or_create(db: &CardDatabase) -> Self {
        if let Some(path) = Self::default_save_path() {
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(profile) = serde_json::from_str::<PlayerProfile>(&text) {
                    return profile;
                }
            }
        }
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(2026_1228);
        let profile = Self::new_fresh_install(db, seed);
        let _ = profile.save_default();
        profile
    }

    pub fn default_save_path() -> Option<PathBuf> {
        if let Ok(home) = std::env::var("HOME") {
            return Some(
                PathBuf::from(home)
                    .join(".fantasy-card-game")
                    .join("profile.json"),
            );
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            return Some(
                PathBuf::from(appdata)
                    .join("MelodiumHouse")
                    .join("FantasyCardGame")
                    .join("profile.json"),
            );
        }
        None
    }

    pub fn save_default(&self) -> std::io::Result<()> {
        if let Some(path) = Self::default_save_path() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let json = serde_json::to_string_pretty(self)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            std::fs::write(path, json)?;
        }
        Ok(())
    }

    /// Total unopened booster packs available (from 30-min active play + campaign boss bonuses).
    pub fn total_pending_boosters(&self) -> u32 {
        self.play_timer.pending_boosters + self.progress.bonus_boosters_earned
    }

    /// Progress toward next 30-minute booster pack in seconds (0..1800).
    pub fn booster_timer_secs(&self) -> u64 {
        self.play_timer.accumulated_secs.min(BOOSTER_INTERVAL_SECS)
    }

    /// Crack one 14-card booster pack if available, updating collection & per-device supply caps.
    pub fn open_next_booster(
        &mut self,
        db: &CardDatabase,
        seed: u64,
    ) -> Result<Vec<CardInstance>, String> {
        if self.play_timer.pending_boosters > 0 {
            self.play_timer.pending_boosters -= 1;
        } else if self.progress.bonus_boosters_earned > 0 {
            self.progress.bonus_boosters_earned -= 1;
        } else {
            return Err("No booster packs available yet — play 30 active minutes or defeat a campaign boss!".into());
        }
        let mut rng = GameRng::new(seed);
        match open_booster(
            db,
            &mut self.collection,
            &mut self.pity,
            BASE_SET_ID,
            &mut rng,
        ) {
            BoosterOutcome::Opened { cards } => {
                let _ = self.save_default();
                Ok(cards)
            }
            BoosterOutcome::SetExhausted { .. } => {
                Err("All 10-year supply caps in Base Set 01 are exhausted on this device!".into())
            }
        }
    }

    /// Count how many copies of `card_id` are currently in `active_deck`.
    pub fn deck_count(&self, card_id: &str) -> usize {
        self.active_deck
            .iter()
            .filter(|id| id.as_str() == card_id)
            .count()
    }

    /// Format the supply cap label shown on every card face/inspector.
    pub fn format_supply_badge(&self, card: &CardDef) -> String {
        match card.supply_cap {
            None => "Supply: Unlimited ∞".to_string(),
            Some(cap) => {
                let minted = self.collection.minted_count(BASE_SET_ID, &card.id);
                let remaining = cap.saturating_sub(minted);
                format!("Supply: {}/{} (cap {})", remaining, cap, cap)
            }
        }
    }

    /// Add one copy of `card_id` to `active_deck`, enforcing ownership & max-4-copies rules.
    pub fn add_card_to_deck(&mut self, db: &CardDatabase, card_id: &str) -> Result<(), String> {
        let card = db
            .get(card_id)
            .ok_or_else(|| format!("Unknown card {}", card_id))?;
        let in_deck = self.deck_count(card_id);
        if card.supply_cap.is_some() {
            let owned = self.collection.owned_count(card_id);
            if in_deck >= owned as usize {
                return Err(format!(
                    "You only own {} copy/copies of {}",
                    owned, card.name
                ));
            }
            if in_deck >= 4 {
                return Err(format!("Max 4 copies of {} allowed per deck", card.name));
            }
        }
        if self.active_deck.len() >= 60 {
            return Err("Deck maximum is 60 cards".into());
        }
        self.active_deck.push(card_id.to_string());
        let _ = self.save_default();
        Ok(())
    }

    /// Remove one copy of `card_id` from `active_deck`.
    pub fn remove_card_from_deck(&mut self, card_id: &str) -> bool {
        if let Some(pos) = self.active_deck.iter().position(|id| id == card_id) {
            self.active_deck.remove(pos);
            let _ = self.save_default();
            true
        } else {
            false
        }
    }

    /// Validate whether `active_deck` is legal to play (40+ cards, valid copies).
    pub fn deck_status(&self, db: &CardDatabase) -> Result<(), String> {
        validate_deck(db, &self.active_deck).map_err(|e| format!("{:?}", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_install_profile_has_legal_starter_supply_badges_and_boosters() {
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap();
        let mut profile = PlayerProfile::new_fresh_install(&db, 4242);
        assert_eq!(profile.active_deck.len(), 40);
        assert!(profile.deck_status(&db).is_ok());

        // Basic land shows Unlimited, non-basic shows Supply: remaining/cap
        let forest = db.get("0005").unwrap();
        assert!(profile.format_supply_badge(forest).contains("Unlimited"));
        let orc = db.get("0001").unwrap();
        assert!(profile.format_supply_badge(orc).contains("Supply:"));

        // 30 minutes of active play awards 1 booster of 14 cards
        for _ in 0..30 {
            profile.play_timer.record_action();
            profile.play_timer.tick_active(60);
        }
        assert_eq!(profile.play_timer.finish_match(5, false), 1);
        assert_eq!(profile.total_pending_boosters(), 1);
        let opened = profile.open_next_booster(&db, 999).unwrap();
        assert_eq!(opened.len(), 14);
        assert_eq!(profile.total_pending_boosters(), 0);
    }
}
