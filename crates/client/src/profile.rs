//! Persistent local player profile: randomized first-install starter deck, collection,
//! per-card supply caps, 30-minute booster timer, campaign XP/levels, deck builder, and trade ledger.

use crate::audio::AudioSettings;
use crate::quests::QuestLog;
use fcg_core::card::{CardDatabase, CardDef, Rarity};
use fcg_core::deck::{validate_deck, DECK_SIZE};
use fcg_core::rng::GameRng;
use fcg_progression::booster::{
    mint_reward, open_booster, ActivePlayTimer, BoosterOutcome, PityState, SECONDS_PER_BOOSTER,
};
use fcg_progression::campaign::PlayerProgress;
use fcg_progression::collection::{CardInstance, DeviceCollection};
use fcg_progression::starter::{generate_starter_deck, generate_starter_with_choice_limit};
use fcg_progression::trade::TradeLedger;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
#[cfg(not(target_os = "android"))]
use std::path::Path;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

mod decks;
pub use decks::{SavedDeck, DEFAULT_DECK_TARGETS};

pub const BASE_SET_ID: &str = "base-01";
pub const BOOSTER_INTERVAL_SECS: u64 = SECONDS_PER_BOOSTER;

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
    /// Guest's durable confirmation, resolved against the host ledger on reconnect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_lan_trade: Option<crate::lan_session::PendingLanTrade>,
    pub active_deck: Vec<String>,
    #[serde(default)]
    pub saved_decks: Vec<SavedDeck>,
    /// Set once the new-player tutorial has been closed.
    #[serde(default)]
    pub tutorial_seen: bool,
    #[serde(default)]
    pub reduced_motion: bool,
    #[serde(default)]
    pub audio_settings: AudioSettings,
    #[serde(default)]
    pub quests: QuestLog,
    #[serde(default)]
    pub starter_decks: Vec<Vec<String>>,
    #[serde(default)]
    claimed_rewards: HashSet<String>,
    /// Only profiles loaded explicitly from disk are allowed to autosave.
    #[serde(skip)]
    save_path: Option<PathBuf>,
    #[serde(skip)]
    save_warning: Option<String>,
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
            pending_lan_trade: None,
            starter_decks: vec![starter.card_ids.clone()],
            active_deck: starter.card_ids,
            saved_decks: Vec::new(),
            audio_settings: AudioSettings::default(),
            quests: QuestLog::default(),
            claimed_rewards: HashSet::new(),
            save_path: None,
            save_warning: None,
            tutorial_seen: false,
            reduced_motion: false,
        }
    }

    /// Load the persistent player. Unit tests and the headless smoke test never
    /// share the player's save file.
    pub fn load_or_create(db: &CardDatabase) -> Self {
        if cfg!(test) {
            return Self::new_fresh_install(db, 2026);
        }
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(2026_1228);
        let Some(path) = Self::default_save_path() else {
            let mut profile = Self::new_fresh_install(db, seed);
            profile.save_warning =
                Some("No save directory available. Progress is temporary.".into());
            return profile;
        };
        Self::load_at(db, path, seed)
    }

    fn load_at(db: &CardDatabase, path: PathBuf, seed: u64) -> Self {
        let loaded = fs::read(&path).and_then(|bytes| {
            serde_json::from_slice::<Self>(&bytes)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
        });
        let (mut profile, new) = match loaded {
            Ok(profile) => (profile, false),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (Self::new_fresh_install(db, seed), true)
            }
            Err(error) => {
                // Never overwrite an unreadable save with a fresh collection.
                let mut profile = Self::new_fresh_install(db, seed);
                profile.save_warning = Some(format!(
                    "Could not load {} ({error}). Playing without saving.",
                    path.display()
                ));
                return profile;
            }
        };
        profile.save_path = Some(path);
        let legacy = profile.starter_decks.is_empty();
        if legacy {
            // Reconstruct the original list without minting any copies into the live collection.
            let original = Self::new_fresh_install(db, profile.first_install_seed);
            profile.starter_decks.push(original.active_deck);
        }
        let rewards = profile.claim_progression_rewards(db);
        if new || legacy || !rewards.is_empty() {
            if let Err(error) = profile.save_default() {
                profile.save_warning = Some(format!("Could not save progress ({error})."));
            }
        }
        profile
    }

    pub fn save_warning(&self) -> Option<&str> {
        self.save_warning.as_deref()
    }

    #[cfg(target_os = "android")]
    pub fn default_save_path() -> Option<PathBuf> {
        Some(PathBuf::from(crate::platform::default_save_dir()).join("profile.json"))
    }

    #[cfg(not(target_os = "android"))]
    pub fn default_save_path() -> Option<PathBuf> {
        let resolve = || {
            #[cfg(windows)]
            let exe = Some(std::env::current_exe().ok()?);
            #[cfg(not(windows))]
            let exe = None::<PathBuf>;
            let dir = |key| {
                std::env::var_os(key)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
            };
            Self::desktop_save_path(
                exe.as_deref(),
                dir("HOME").as_deref(),
                dir("APPDATA").as_deref(),
            )
        };
        // Controller settings use this same path. Keep their location fixed
        // for the session even if Setup repairs or removes the marker.
        #[cfg(windows)]
        {
            static PATH: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
            PATH.get_or_init(resolve).clone()
        }
        #[cfg(not(windows))]
        resolve()
    }

    #[cfg(not(target_os = "android"))]
    fn desktop_save_path(
        windows_exe: Option<&Path>,
        home: Option<&Path>,
        appdata: Option<&Path>,
    ) -> Option<PathBuf> {
        if let Some(exe) = windows_exe {
            // A shortcut can start in any folder. Only trust the marker
            // beside the executable. An unreadable marker must never let
            // the second copy overwrite the primary player's collection.
            match fs::symlink_metadata(exe.with_file_name("second-copy.flag")) {
                Ok(marker) if marker.is_file() => {
                    let dir = appdata
                        .filter(|dir| dir.is_absolute())
                        .map(|dir| dir.join("MelodiumHouse").join("FantasyCardGameSecondCopy"))
                        .or_else(|| {
                            home.filter(|dir| dir.is_absolute())
                                .map(|dir| dir.join(".fantasy-card-game-second"))
                        })?;
                    return Some(dir.join("profile.json"));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                _ => return None,
            }
        }
        // Preserve existing saves, including Windows players with HOME set.
        home.map(|dir| dir.join(".fantasy-card-game"))
            .or_else(|| appdata.map(|dir| dir.join("MelodiumHouse").join("FantasyCardGame")))
            .map(|dir| dir.join("profile.json"))
    }

    /// Write a complete file alongside the original before replacing it, so
    /// partial writes and serialization failures leave the old profile intact.
    pub fn save_default(&self) -> io::Result<()> {
        let Some(path) = &self.save_path else {
            return match self.save_warning() {
                Some(warning) => Err(io::Error::other(warning.to_owned())),
                None => Ok(()),
            };
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp = path.with_extension(format!("{}.{}.tmp", std::process::id(), nonce));
        let file = fs::File::create_new(&temp)?;
        let write = || -> io::Result<()> {
            let mut out = io::BufWriter::new(file);
            serde_json::to_writer(&mut out, self).map_err(io::Error::other)?;
            out.flush()?;
            out.get_ref().sync_all()?;
            drop(out);
            fs::rename(&temp, path)
        };
        let result = write();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }

    /// Reserve the four level Choice rewards, then account for randomized
    /// starter composition using the original lists, even after trades.
    fn remaining_choice_rewards(&self, db: &CardDatabase) -> usize {
        let starters = self
            .starter_decks
            .iter()
            .flatten()
            .filter(|id| db.get(id).is_some_and(|card| card.rarity == Rarity::Choice))
            .count();
        let total = db
            .supply_economy
            .one_time_direct_cards
            .get("Choice")
            .copied()
            .unwrap_or(30);
        (total as usize).saturating_sub(4 + starters)
    }

    /// Claim all previously earned card rewards, including those from older
    /// saves. The caller saves these changes together with the XP award.
    pub fn claim_progression_rewards(&mut self, db: &CardDatabase) -> Vec<CardInstance> {
        let mut cards = Vec::new();
        let starters = 1
            + usize::from(self.progress.level >= 2)
            + usize::from(self.progress.is_chapter_unlocked(1));
        while self.starter_decks.len() < starters {
            let seed = self
                .first_install_seed
                .wrapping_add(self.starter_decks.len() as u64);
            let budget = self.remaining_choice_rewards(db);
            let Some(deck) = (0..8).find_map(|attempt| {
                generate_starter_with_choice_limit(
                    db,
                    &mut self.collection,
                    BASE_SET_ID,
                    seed.wrapping_add(3 * attempt),
                    budget,
                )
                .ok()
            }) else {
                break;
            };
            self.starter_decks.push(deck.card_ids);
            cards.extend(deck.minted_instances);
        }
        let mut rng = GameRng::new(self.first_install_seed ^ self.claimed_rewards.len() as u64);
        for (key, rarity) in self
            .progress
            .earned_direct_cards(self.remaining_choice_rewards(db))
        {
            if self.claimed_rewards.contains(&key) {
                continue;
            }
            if let Some(card) = mint_reward(db, &mut self.collection, BASE_SET_ID, rarity, &mut rng)
            {
                cards.push(card);
                self.claimed_rewards.insert(key);
            }
        }
        cards
    }

    /// Total unopened booster packs available (from 30-min active play + campaign boss bonuses).
    pub fn total_pending_boosters(&self) -> u32 {
        self.play_timer
            .pending_boosters
            .saturating_add(self.progress.bonus_boosters_earned)
    }

    /// Progress toward next 30-minute booster pack in seconds (0..1800).
    pub fn booster_timer_secs(&self) -> u64 {
        self.play_timer.accumulated_secs.min(BOOSTER_INTERVAL_SECS)
    }

    /// Open an earned pack. An empty successful result means the entire set was
    /// exhausted and the player received XP and cosmetic shards instead.
    pub fn open_next_booster(
        &mut self,
        db: &CardDatabase,
        seed: u64,
    ) -> Result<Vec<CardInstance>, String> {
        if self.total_pending_boosters() == 0 {
            return Err(
                "No packs available yet. Play 30 active minutes, level up or defeat a boss!".into(),
            );
        }
        // Persist the opened pack and deducted reward together before showing it.
        let mut next = self.clone();
        let cards = match open_booster(
            db,
            &mut next.collection,
            &mut next.pity,
            BASE_SET_ID,
            &mut GameRng::new(seed),
        ) {
            BoosterOutcome::Opened { cards } => cards,
            BoosterOutcome::OwnershipFull => {
                return Err("Collection full. Trade away cards to open this pack.".into());
            }
            BoosterOutcome::SetExhausted {
                bonus_xp,
                cosmetic_shards,
            } => {
                next.progress.add_xp(bonus_xp);
                next.progress.cosmetic_shards += cosmetic_shards;
                Vec::new()
            }
        };
        if next.play_timer.pending_boosters > 0 {
            next.play_timer.pending_boosters -= 1;
        } else {
            next.progress.bonus_boosters_earned -= 1;
        }
        next.save_default()
            .map_err(|e| format!("Could not save pack. Pack kept unopened. {e}"))?;
        *self = next;
        Ok(cards)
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
            None => "Supply: Unlimited".to_string(),
            Some(cap) => {
                let minted = self.collection.minted_count(BASE_SET_ID, &card.id);
                let remaining = cap.saturating_sub(minted);
                format!("Supply: {}/{} (cap {})", remaining, cap, cap)
            }
        }
    }

    /// Adding and playing cards use the same limits, including Crown copies.
    pub fn add_card_to_deck(&mut self, db: &CardDatabase, card_id: &str) -> Result<(), String> {
        if self.active_deck.len() >= DECK_SIZE {
            return Err(format!(
                "Deck full. Remove a card before adding another ({DECK_SIZE} maximum)."
            ));
        }
        self.check_incoming(db, card_id)?;
        self.active_deck.push(card_id.to_string());
        if let Err(error) = self.save_default() {
            self.active_deck.pop();
            return Err(format!("Could not save deck. {error}"));
        }
        Ok(())
    }

    /// Remove one copy of the chosen card, preserving the deck if saving fails.
    pub fn remove_card_from_deck(&mut self, card_id: &str) -> bool {
        let Some(pos) = self.active_deck.iter().position(|id| id == card_id) else {
            return false;
        };
        let removed = self.active_deck.remove(pos);
        if self.save_default().is_err() {
            self.active_deck.insert(pos, removed);
            return false;
        }
        true
    }

    fn check_ownership(&self, card: &CardDef, count: u32) -> Result<(), String> {
        let owned = self.collection.owned_count(&card.id);
        if owned < count {
            return Err(format!(
                "{} requires {count} copies, but you own {owned}.",
                card.name
            ));
        }
        Ok(())
    }

    fn check_deck(&self, db: &CardDatabase, deck: &[String]) -> Result<(), String> {
        validate_deck(db, deck).map_err(|error| error.to_string())?;
        let mut seen = HashSet::new();
        for id in deck {
            let card = db.get(id).expect("validated card ID");
            if !card.is_basic_land() && seen.insert(id) {
                self.check_ownership(card, deck.iter().filter(|v| *v == id).count() as u32)?;
            }
        }
        Ok(())
    }

    /// A saved deck can become unplayable after trading away cards.
    pub fn deck_status(&self, db: &CardDatabase) -> Result<(), String> {
        self.check_deck(db, &self.active_deck)
    }

    pub fn select_starter_deck(&mut self, db: &CardDatabase, index: usize) -> Result<(), String> {
        let deck = self
            .starter_decks
            .get(index)
            .ok_or("Starter deck not unlocked")?;
        self.check_deck(db, deck)?;
        self.replace_active_deck(deck.clone())
    }

    fn replace_active_deck(&mut self, deck: Vec<String>) -> Result<(), String> {
        let previous = std::mem::replace(&mut self.active_deck, deck);
        if let Err(error) = self.save_default() {
            self.active_deck = previous;
            return Err(format!("Could not save deck. {error}"));
        }
        Ok(())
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

    pub(super) fn test_path() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir()
            .join(format!("fcg-{}-{nonce}", std::process::id()))
            .join("profile.json")
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn second_copy_uses_a_distinct_profile_and_controller_directory() {
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap();
        let root = test_path().parent().unwrap().to_owned();
        let appdata = root.join("Roaming");
        let home = root.join("Home");
        let main = root.join("Primary").join("fantasy-card-game.exe");
        let second = root.join("Second Copy").join("fantasy-card-game.exe");
        let marker = second.with_file_name("second-copy.flag");
        fs::create_dir_all(main.parent().unwrap()).unwrap();
        fs::create_dir_all(second.parent().unwrap()).unwrap();
        fs::write(&marker, []).unwrap();
        let locate = |exe: &Path| PlayerProfile::desktop_save_path(Some(exe), None, Some(&appdata));
        let primary = locate(&main).unwrap();
        let separate = locate(&second).unwrap();
        assert_eq!(
            primary,
            appdata.join("MelodiumHouse/FantasyCardGame/profile.json")
        );
        assert_eq!(
            separate,
            appdata.join("MelodiumHouse/FantasyCardGameSecondCopy/profile.json")
        );
        assert_eq!(
            PlayerProfile::desktop_save_path(Some(&main), Some(&home), Some(&appdata)),
            Some(home.join(".fantasy-card-game/profile.json"))
        );
        assert_eq!(
            PlayerProfile::desktop_save_path(Some(&second), Some(&home), Some(&appdata)),
            Some(separate.clone())
        );
        assert_eq!(
            PlayerProfile::desktop_save_path(Some(&second), Some(&home), None),
            Some(home.join(".fantasy-card-game-second/profile.json"))
        );
        PlayerProfile::load_at(&db, primary.clone(), 11);
        let original = fs::read(&primary).unwrap();
        fs::write(primary.with_file_name("controller.json"), b"primary").unwrap();
        let other = PlayerProfile::load_at(&db, separate.clone(), 22);
        assert_eq!(other.first_install_seed, 22);
        assert!(!separate.with_file_name("controller.json").exists());
        assert_eq!(fs::read(&primary).unwrap(), original);

        fs::remove_file(&marker).unwrap();
        fs::create_dir(&marker).unwrap();
        assert!(
            locate(&second).is_none(),
            "ambiguous marker must disable saving"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_profile_restores_starters_and_claims_earned_cards_once() {
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap();
        let path = test_path();
        let mut legacy = PlayerProfile::new_fresh_install(&db, 47);
        assert!(legacy.save_path.is_none());
        legacy.progress.record_campaign_win(0, 0, false);
        legacy.progress.record_campaign_win(0, 1, false);
        let original = legacy.active_deck.clone();
        legacy.active_deck.pop();
        let mut json = serde_json::to_value(&legacy).unwrap();
        for key in [
            "starter_decks",
            "saved_decks",
            "claimed_rewards",
            "quests",
            "audio_settings",
        ] {
            json.as_object_mut().unwrap().remove(key);
        }
        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();

        let mut restored = PlayerProfile::load_at(&db, path.clone(), 1);
        assert_eq!(restored.first_install_seed, 47);
        assert_eq!(restored.active_deck, legacy.active_deck);
        assert_eq!(restored.starter_decks[0], original);
        assert_eq!(restored.starter_decks.len(), 2);
        assert_eq!(restored.collection.owned.len(), 23 * 2 + 2);
        restored.audio_settings.muted = true;
        restored.select_starter_deck(&db, 1).unwrap();
        let reloaded = PlayerProfile::load_at(&db, path.clone(), 2);
        assert_eq!(reloaded.collection, restored.collection);
        assert_eq!(reloaded.active_deck, restored.starter_decks[1]);
        assert!(reloaded.audio_settings.muted);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn invalid_save_is_preserved_and_failed_pack_save_keeps_reward() {
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap();
        let path = test_path();
        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(&path, b"{broken").unwrap();
        let mut profile = PlayerProfile::load_at(&db, path.clone(), 14);
        assert!(profile.save_warning().is_some());
        assert!(profile.save_default().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{broken");

        // A file in place of the save directory forces an I/O failure.
        profile.save_path = Some(path.join("profile.json"));
        profile.play_timer.pending_boosters = 1;
        let before = profile.collection.clone();
        assert!(profile.open_next_booster(&db, 11).is_err());
        assert_eq!(profile.total_pending_boosters(), 1);
        assert_eq!(profile.pity, PityState::default());
        assert_eq!(profile.collection, before);
        assert_eq!(fs::read(&path).unwrap(), b"{broken");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn campaign_and_levels_grant_the_one_time_budget_without_replacing_active_deck() {
        use fcg_progression::campaign::CAMPAIGN_CHAPTERS;
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap();
        let mut profile = PlayerProfile::new_fresh_install(&db, 37);
        let active = profile.active_deck.clone();
        for chapter in CAMPAIGN_CHAPTERS {
            for battle in 0..chapter.regular_battles {
                profile
                    .progress
                    .record_campaign_win(chapter.index, battle, false);
                profile.claim_progression_rewards(&db);
            }
            if chapter.has_boss {
                profile.progress.record_campaign_win(chapter.index, 0, true);
                let cards = profile.claim_progression_rewards(&db);
                assert!(cards
                    .iter()
                    .any(|card| db.get(&card.card_id).unwrap().rarity == Rarity::Renowned));
            }
        }
        profile.progress.add_xp(40_000);
        profile.claim_progression_rewards(&db);
        let expected: u32 = db.supply_economy.one_time_direct_cards.values().sum();
        assert_eq!(profile.collection.owned.len(), expected as usize);
        let mut tiers = std::collections::HashMap::new();
        for card in &profile.collection.owned {
            let rarity = db.get(&card.card_id).unwrap().rarity;
            *tiers.entry(format!("{rarity:?}")).or_insert(0) += 1;
        }
        assert_eq!(tiers, db.supply_economy.one_time_direct_cards);
        assert_eq!(
            profile.total_pending_boosters(),
            db.supply_economy.one_time_boosters
        );
        assert_eq!(profile.active_deck, active);
        assert_eq!(profile.starter_decks.len(), 3);
        for index in 0..3 {
            profile.select_starter_deck(&db, index).unwrap();
            profile.deck_status(&db).unwrap();
        }
        profile.progress.record_campaign_win(5, 0, true);
        profile.progress.record_campaign_win(2, 0, false);
        assert!(profile.claim_progression_rewards(&db).is_empty());
        assert_eq!(
            profile.total_pending_boosters(),
            db.supply_economy.one_time_boosters
        );
    }

    #[test]
    fn deck_limits_and_ownership_apply_after_trade_and_when_restoring() {
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap();
        let mut profile = PlayerProfile::new_fresh_install(&db, 91);
        assert!(profile.add_card_to_deck(&db, "0005").is_err());
        let sold = profile.collection.owned[0].clone();
        profile.collection.remove_for_trade(&sold.serial).unwrap();
        assert!(profile.deck_status(&db).unwrap_err().contains("own"));
        profile.active_deck.clear();
        assert!(profile.select_starter_deck(&db, 0).is_err());
        assert!(profile.active_deck.is_empty());
        for (rarity, limit) in [(Rarity::Crown, 2), (Rarity::Folk, 3)] {
            let card = db.all().iter().find(|c| c.rarity == rarity).unwrap();
            for _ in 0..=limit {
                profile
                    .collection
                    .mint_card(&db, BASE_SET_ID, &card.id)
                    .unwrap();
            }
            for _ in 0..limit {
                profile.add_card_to_deck(&db, &card.id).unwrap();
            }
            assert!(profile.add_card_to_deck(&db, &card.id).is_err());
        }
        while profile.active_deck.len() < DECK_SIZE {
            profile.add_card_to_deck(&db, "0005").unwrap();
        }
        profile.deck_status(&db).unwrap();
    }

    #[test]
    fn exhausted_set_grants_xp_and_shards_instead_of_spending_a_pack_for_nothing() {
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap();
        let mut profile = PlayerProfile::new_fresh_install(&db, 18);
        let ledger = profile.collection.sets.get_mut(BASE_SET_ID).unwrap();
        for card in db.all() {
            if let Some(cap) = card.supply_cap {
                ledger.minted_by_card.insert(card.id.clone(), cap);
            }
        }
        profile.progress.level = 30;
        profile.play_timer.pending_boosters = 1;
        assert!(profile.open_next_booster(&db, 17).unwrap().is_empty());
        assert_eq!(profile.progress.total_xp, 250);
        assert_eq!(profile.progress.cosmetic_shards, 50);
        assert_eq!(profile.total_pending_boosters(), 0);
        assert!(profile.open_next_booster(&db, 17).is_err());
    }
}
