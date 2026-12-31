//! Short, mastered one-shots shared by the Windows and Android clients.

use fcg_core::card::Faction;
use fcg_core::ux::GameEvent;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

static RECORDINGS: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/sounds.rs"));

#[derive(Debug, Clone, Deserialize)]
pub struct SfxBank {
    pub sample_rate: u32,
    pub sounds: HashMap<String, f32>,
}

impl SfxBank {
    pub fn load_default() -> Self {
        serde_json::from_str(include_str!("../../../data/sfx.json")).expect("sound mix")
    }

    pub fn wav(&self, key: &str) -> Option<&'static [u8]> {
        RECORDINGS
            .binary_search_by_key(&key, |(name, _)| *name)
            .ok()
            .map(|i| RECORDINGS[i].1)
    }

    pub fn gain(&self, key: &str) -> f32 {
        self.sounds.get(key).copied().unwrap_or(0.0)
    }
}

/// User-facing audio mixer settings with Master, SFX, Music sliders and Mute toggle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AudioSettings {
    pub master_volume: f32,
    pub sfx_volume: f32,
    pub music_volume: f32,
    pub muted: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master_volume: 0.85,
            sfx_volume: 0.90,
            music_volume: 0.60,
            muted: false,
        }
    }
}

impl AudioSettings {
    pub fn effective_sfx_gain(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            (self.master_volume.clamp(0.0, 1.0) * self.sfx_volume.clamp(0.0, 1.0)).clamp(0.0, 1.0)
        }
    }

    pub fn effective_music_gain(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            (self.master_volume.clamp(0.0, 1.0) * self.music_volume.clamp(0.0, 1.0)).clamp(0.0, 1.0)
        }
    }
}

fn faction_cast_sfx(faction: Option<Faction>) -> &'static str {
    match faction {
        Some(Faction::Verdant) => "cast_verdant",
        Some(Faction::Frost) => "cast_frost",
        Some(Faction::Shadow) => "cast_shadow",
        Some(Faction::Ember) => "cast_ember",
        Some(Faction::Dawn) => "cast_dawn",
        Some(Faction::Colorless) | None => "cast_colorless",
    }
}

fn faction_attack_sfx(faction: Option<Faction>) -> &'static str {
    match faction {
        Some(Faction::Verdant) => "attack_verdant",
        Some(Faction::Frost) => "attack_frost",
        Some(Faction::Shadow) => "attack_shadow",
        Some(Faction::Ember) => "attack_ember",
        Some(Faction::Dawn) => "attack_dawn",
        Some(Faction::Colorless) | None => "attack_colorless",
    }
}

/// Exhaustively map EVERY `GameEvent` variant to a sound key in `data/sfx.json`.
/// Uses distinct per-faction flavors for casting and attacking.
pub fn event_to_sfx(event: &GameEvent, faction: Option<Faction>) -> &'static str {
    match event {
        GameEvent::CardMoved { .. } => "card_move",
        GameEvent::CardDrawn { .. } => "card_draw",
        GameEvent::LandPlayed { .. } => "land_play",
        GameEvent::PermanentTapped { tapped: true, .. } => "tap",
        GameEvent::PermanentTapped { tapped: false, .. } => "untap",
        GameEvent::PermanentEnteredPlay { .. } => "enter_play",
        GameEvent::PermanentDestroyed { .. } => "destroy",
        GameEvent::DamageDealt {
            is_combat: true, ..
        }
        | GameEvent::DamageAttributed {
            is_combat: true, ..
        } => "damage_combat",
        GameEvent::DamageDealt {
            is_combat: false, ..
        }
        | GameEvent::DamageAttributed {
            is_combat: false, ..
        } => "damage_spell",
        GameEvent::LifeChanged { delta, .. } => {
            if *delta >= 0 {
                "life_gain"
            } else {
                "life_loss"
            }
        }
        GameEvent::TriggerFired { .. } => "trigger",
        GameEvent::StackPushed { .. } => faction_cast_sfx(faction),
        GameEvent::StackResolved { .. } => "resolve",
        GameEvent::SpellCountered { .. } => "counter",
        GameEvent::GearEquipped { .. } => "equip",
        GameEvent::CrystalStored { .. } => "crystal_store",
        GameEvent::CrystalSpent { .. } => "crystal_spend",
        GameEvent::SpellAmplified { .. } => "amplified",
        GameEvent::TokenCreated { .. } => "token_create",
        GameEvent::CardDiscarded { .. } => "discard",
        GameEvent::DeckShuffled { .. } => "shuffle",
        GameEvent::TurnStarted { .. } => "turn_start",
        GameEvent::PhaseChanged { .. } => "phase_change",
        GameEvent::PriorityPassed { .. } => "priority_pass",
        GameEvent::TimeOfDayChanged { .. } => "time_of_day",
        GameEvent::CombatDeclared {
            attackers,
            blockers,
        } => {
            // A block declaration repeats the original attacker list.
            if !blockers.is_empty() {
                "block"
            } else if !attackers.is_empty() {
                faction_attack_sfx(faction)
            } else {
                "phase_change"
            }
        }
        GameEvent::BoosterOpened { .. } => "booster_open",
        GameEvent::LevelUp { .. } => "level_up",
        GameEvent::TradeCompleted { .. } => "trade_complete",
        GameEvent::MatchEnded { winner } => match winner {
            Some(_) => "victory_fanfare",
            None => "draw_chime",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn embedded_effects_are_unique_playable_and_mixed() {
        let bank = SfxBank::load_default();
        assert_eq!(bank.sample_rate, 24_000);
        assert_eq!(bank.sounds.len(), 48);
        assert_eq!(RECORDINGS.len(), bank.sounds.len());
        assert!(bank.wav("unknown").is_none());
        assert_eq!(bank.gain("unknown"), 0.0);

        // All shipped masters use a canonical 44-byte PCM header, no metadata.
        let mut unique = HashSet::new();
        for key in bank.sounds.keys() {
            let wav = bank.wav(key).unwrap_or_else(|| panic!("missing {key}"));
            assert!(wav.len() > 44 && wav.len() % 2 == 0, "{key}");
            let word = |i| u32::from_le_bytes(wav[i..i + 4].try_into().unwrap());
            assert_eq!(&wav[..4], b"RIFF", "{key}");
            assert_eq!(word(4) as usize + 8, wav.len(), "{key}");
            assert_eq!(&wav[8..16], b"WAVEfmt ", "{key}");
            assert_eq!(word(16), 16);
            assert_eq!(&wav[20..24], &[1, 0, 1, 0], "expected mono PCM in {key}");
            assert_eq!(word(24), bank.sample_rate, "{key}");
            assert_eq!(word(28), bank.sample_rate * 2);
            assert_eq!(&wav[32..36], &[2, 0, 16, 0], "expected 16-bit in {key}");
            assert_eq!(&wav[36..40], b"data", "{key}");
            assert_eq!(word(40) as usize + 44, wav.len(), "{key}");

            let pcm = &wav[44..];
            assert!(unique.insert(pcm), "duplicate audio for {key}");
            assert!(pcm.ends_with(&[0, 0]), "abrupt ending in {key}");
            let peak = pcm
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&b| i16::from_le_bytes(b).unsigned_abs())
                .max()
                .unwrap();
            assert!((1024..32767).contains(&peak), "silent or clipped {key}");
            let gain = bank.gain(key);
            assert!(gain > 0.0 && gain <= 1.0, "invalid gain for {key}");
        }
    }
}
