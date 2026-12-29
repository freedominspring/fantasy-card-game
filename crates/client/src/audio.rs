//! Procedural sfxr-style audio synthesizer and 100%-coverage `GameEvent` SFX router.
//!
//! All sound effects are synthesized from `data/sfx.json` (small text parameters) at
//! runtime/first-run — zero binary audio files are committed to Git.

use fcg_core::card::Faction;
use fcg_core::ux::GameEvent;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaveKind {
    Sine,
    Square,
    Saw,
    Triangle,
    Noise,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SfxParams {
    pub wave: WaveKind,
    pub freq_start: f32,
    pub freq_end: f32,
    pub duration_ms: u32,
    pub attack_ms: u32,
    pub decay_ms: u32,
    pub volume: f32,
    pub vibrato_hz: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SfxBank {
    pub sample_rate: u32,
    pub sounds: HashMap<String, SfxParams>,
}

impl SfxBank {
    /// Load the built-in procedural SFX parameter bank from `data/sfx.json`.
    pub fn load_default() -> Self {
        let raw = include_str!("../../../data/sfx.json");
        serde_json::from_str(raw).expect("data/sfx.json must be valid JSON")
    }

    /// Synthesize mono 32-bit float PCM samples in `[-1.0, 1.0]` for `id`.
    pub fn synthesize_pcm(&self, id: &str) -> Option<Vec<f32>> {
        let p = self.sounds.get(id)?;
        let sr = self.sample_rate as f32;
        let total = ((p.duration_ms as f32 / 1000.0) * sr).max(1.0) as usize;
        let attack_samples = ((p.attack_ms as f32 / 1000.0) * sr).max(1.0);
        let mut phase = 0.0f32;
        let mut noise_state = 0x1234_5678u32;
        let mut out = Vec::with_capacity(total);

        for i in 0..total {
            let t = i as f32 / total as f32;
            let time_s = i as f32 / sr;
            let vibrato = if p.vibrato_hz > 0.0 {
                1.0 + 0.04 * (TAU * p.vibrato_hz * time_s).sin()
            } else {
                1.0
            };
            let freq = (p.freq_start + (p.freq_end - p.freq_start) * t) * vibrato;
            phase = (phase + freq / sr) % 1.0;

            let raw_sample = match p.wave {
                WaveKind::Sine => (TAU * phase).sin(),
                WaveKind::Square => {
                    if phase < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                WaveKind::Saw => 2.0 * phase - 1.0,
                WaveKind::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
                WaveKind::Noise => {
                    noise_state = noise_state.wrapping_mul(1664525).wrapping_add(1013904223);
                    ((noise_state >> 9) as f32 / ((1u32 << 23) as f32)) * 2.0 - 1.0
                }
            };

            let env = if (i as f32) < attack_samples {
                i as f32 / attack_samples
            } else {
                (1.0 - t).max(0.0)
            };

            out.push((raw_sample * env * p.volume).clamp(-1.0, 1.0));
        }

        Some(out)
    }

    /// Encode synthesized PCM into an in-memory 16-bit mono WAV buffer ready for playback or runtime caching.
    pub fn synthesize_wav(&self, id: &str) -> Option<Vec<u8>> {
        let pcm = self.synthesize_pcm(id)?;
        let data_bytes = (pcm.len() * 2) as u32;
        let mut wav = Vec::with_capacity(44 + data_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
        wav.extend_from_slice(&1u16.to_le_bytes()); // Mono
        wav.extend_from_slice(&self.sample_rate.to_le_bytes());
        wav.extend_from_slice(&(self.sample_rate * 2).to_le_bytes()); // Byte rate
        wav.extend_from_slice(&2u16.to_le_bytes()); // Block align
        wav.extend_from_slice(&16u16.to_le_bytes()); // Bits per sample
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        for s in pcm {
            let v = (s * i16::MAX as f32) as i16;
            wav.extend_from_slice(&v.to_le_bytes());
        }
        Some(wav)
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

/// Exhaustively map EVERY `GameEvent` variant to a procedural SFX key in `data/sfx.json`.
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
            if !attackers.is_empty() {
                faction_attack_sfx(faction)
            } else if !blockers.is_empty() {
                "block"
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
