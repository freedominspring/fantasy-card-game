//! Cross-platform graphical client library for Fantasy Card Game (by Melodium House).
//!
//! Provides:
//! - Unified Touch + Xbox/Android Gamepad (`gilrs`) + Mouse & Keyboard `InputRouter` (`input.rs`)
//! - Responsive Portrait, Landscape, Android TV, and Desktop `LayoutSpec` (`layout.rs`)
//! - Exhaustive 100%-coverage `GameEvent` -> Animation (`anim.rs`) & Procedural SFX (`audio.rs`)
//! - Data-driven Credits screen (`credits.rs`, `data/credits.json`)
//! - Victory/Defeat/Draw + `MatchStats` screen state (`screens.rs`)
//! - Bevy 0.15 graphical binary (`--features gui --bin fantasy-card-game`)

pub mod anim;
#[cfg(feature = "gui")]
pub mod app;
pub mod audio;
pub mod credits;
pub mod input;
pub mod lan_session;
pub mod layout;
pub mod platform;
pub mod polish;
pub mod profile;
pub mod quests;
pub mod screens;

use crate::anim::{event_to_animation, ActiveAnimation};
use crate::audio::{event_to_sfx, AudioSettings};
use crate::input::InputRouter;
use crate::layout::{DeviceFormFactor, LayoutSpec};
use fcg_core::card::{CardDatabase, Faction};
use fcg_core::state::{GameState, PermanentId, PlayerId};
use fcg_core::ux::{GameEvent, PhaseStops, TurnTimerConfig, TurnTimerState};

/// Snapshot passed to the 2D renderer every frame to draw highlights, rope timer, and animations.
#[derive(Debug, Clone)]
pub struct ClientFrameState {
    pub local_player: PlayerId,
    pub playable_hand_indices: Vec<usize>,
    pub legal_attackers: Vec<PermanentId>,
    pub hovered_auto_tap_preview: Option<Vec<PermanentId>>,
    pub pending_events: Vec<GameEvent>,
    pub active_animations: Vec<ActiveAnimation>,
    pub pending_sfx_keys: Vec<&'static str>,
    pub audio_settings: AudioSettings,
    pub phase_stops: PhaseStops,
    pub turn_timer: TurnTimerState,
    pub input: InputRouter,
    pub layout: LayoutSpec,
}

impl ClientFrameState {
    pub fn new(local_player: PlayerId) -> Self {
        Self {
            local_player,
            playable_hand_indices: Vec::new(),
            legal_attackers: Vec::new(),
            hovered_auto_tap_preview: None,
            pending_events: Vec::new(),
            active_animations: Vec::new(),
            pending_sfx_keys: Vec::new(),
            audio_settings: AudioSettings::default(),
            phase_stops: PhaseStops::default(),
            turn_timer: TurnTimerState::new(TurnTimerConfig::default()),
            input: InputRouter::default(),
            layout: LayoutSpec::compute(1080, 2400, DeviceFormFactor::Handheld),
        }
    }

    /// Recompute layout live on screen rotation or window resize without losing state.
    pub fn on_resize(&mut self, viewport_w: u32, viewport_h: u32, form_factor: DeviceFormFactor) {
        self.layout = LayoutSpec::compute(viewport_w, viewport_h, form_factor);
        if form_factor == DeviceFormFactor::AndroidTv {
            self.input.mode = crate::input::InputMode::Gamepad;
            self.input.focus.visible = true;
        }
    }

    /// Synchronize highlights, auto-tap preview, drained animation events, and procedural SFX queue.
    pub fn sync_from_engine(
        &mut self,
        db: &CardDatabase,
        state: &mut GameState,
        hovered_hand_index: Option<usize>,
    ) {
        self.playable_hand_indices = state.playable_hand_indices(db, self.local_player);
        self.legal_attackers = state.legal_attackers(db, self.local_player);
        self.hovered_auto_tap_preview = hovered_hand_index
            .and_then(|idx| state.preview_auto_tap_for_hand_card(db, self.local_player, idx, 1));
        self.pending_events = state.drain_events();
        for ev in &self.pending_events {
            let faction = infer_event_faction(db, ev);
            self.active_animations.push(ActiveAnimation {
                spec: event_to_animation(ev),
                elapsed_secs: 0.0,
            });
            self.pending_sfx_keys.push(event_to_sfx(ev, faction));
        }
    }

    /// Advance active animations by `dt_secs` and prune finished ones.
    pub fn tick_animations(&mut self, dt_secs: f32) {
        for a in &mut self.active_animations {
            a.elapsed_secs += dt_secs;
        }
        self.active_animations.retain(|a| !a.is_done());
    }
}

fn infer_event_faction(db: &CardDatabase, ev: &GameEvent) -> Option<Faction> {
    let card_id = match ev {
        GameEvent::StackPushed { card_id, .. }
        | GameEvent::StackResolved { card_id, .. }
        | GameEvent::SpellAmplified { card_id, .. }
        | GameEvent::PermanentEnteredPlay { card_id, .. }
        | GameEvent::CardMoved { card_id, .. } => Some(card_id.as_str()),
        GameEvent::DamageAttributed { source_card_id, .. } => Some(source_card_id.as_str()),
        _ => None,
    }?;
    db.get(card_id)?.factions.first().copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::SfxBank;
    use crate::credits::{open_credits_url, CreditsData};
    use crate::screens::{VictoryButton, VictoryScreenState};
    use fcg_ai::Difficulty;
    use fcg_core::deck::build_starter_deck;
    use fcg_core::stats::{MatchStats, ProgressionSnapshot};

    #[test]
    fn client_frame_syncs_highlights_and_events() {
        let json = include_str!("../../../data/cards.json");
        let db = CardDatabase::from_json(json).unwrap();
        let d0 = build_starter_deck(&db, Faction::Ember);
        let d1 = build_starter_deck(&db, Faction::Verdant);
        let mut state = GameState::new(&db, d0, d1, 12).unwrap();
        let mut frame = ClientFrameState::new(state.active_player);
        frame.sync_from_engine(&db, &mut state, Some(0));
        assert!(!frame.playable_hand_indices.is_empty());
    }

    #[test]
    fn every_game_event_variant_has_animation_and_sfx() {
        let bank = SfxBank::load_default();
        let samples = GameEvent::all_sample_variants();
        assert!(samples.len() >= 25, "Expected all GameEvent variants");

        for ev in &samples {
            let anim = event_to_animation(ev);
            assert!(
                anim.duration_secs > 0.0,
                "Event {:?} missing non-zero animation duration",
                ev
            );
            assert!(
                !anim.label.is_empty(),
                "Event {:?} missing animation label",
                ev
            );

            // Verify every faction flavor maps to a real, non-silent procedural SFX in data/sfx.json
            for faction in [
                None,
                Some(Faction::Verdant),
                Some(Faction::Frost),
                Some(Faction::Shadow),
                Some(Faction::Ember),
                Some(Faction::Dawn),
                Some(Faction::Colorless),
            ] {
                let sfx_key = event_to_sfx(ev, faction);
                let wav = bank.synthesize_wav(sfx_key).unwrap_or_else(|| {
                    panic!(
                        "SFX key '{}' for event {:?} (faction {:?}) missing in data/sfx.json",
                        sfx_key, ev, faction
                    )
                });
                assert!(wav.len() > 44, "Synthesized WAV for '{}' is empty", sfx_key);
            }
        }

        // Verify distinct per-faction cast & attack flavors
        let cast_ev = GameEvent::StackPushed {
            controller: PlayerId::P0,
            card_id: "0001".into(),
        };
        let atk_ev = GameEvent::CombatDeclared {
            attackers: vec![1],
            blockers: vec![],
        };
        assert_ne!(
            event_to_sfx(&cast_ev, Some(Faction::Ember)),
            event_to_sfx(&cast_ev, Some(Faction::Frost))
        );
        assert_ne!(
            event_to_sfx(&atk_ev, Some(Faction::Verdant)),
            event_to_sfx(&atk_ev, Some(Faction::Shadow))
        );
    }

    #[test]
    fn audio_settings_sliders_and_mute_work() {
        let mut s = AudioSettings::default();
        assert!(s.effective_sfx_gain() > 0.5);
        assert!(s.effective_music_gain() > 0.3);
        s.muted = true;
        assert_eq!(s.effective_sfx_gain(), 0.0);
        assert_eq!(s.effective_music_gain(), 0.0);
    }

    #[test]
    fn credits_data_has_melodium_house_and_tv_does_not_open_browser() {
        let c = CreditsData::load_default();
        assert_eq!(c.studio_line, "By Melodium House");
        assert_eq!(c.website_display, "MelodiumHouse.com");
        assert!(c.license_line.contains("MIT License"));
        assert!(c.license_line.contains("Melodium House"));
        assert!(!c.sections.is_empty());
        // On Android TV, selecting the URL does NOT spawn a browser
        assert!(!open_credits_url(
            &c.website_url,
            DeviceFormFactor::AndroidTv
        ));
    }

    #[test]
    fn victory_screen_navigation_cycles_all_buttons() {
        let json = include_str!("../../../data/cards.json");
        let db = CardDatabase::from_json(json).unwrap();
        let d0 = build_starter_deck(&db, Faction::Ember);
        let d1 = build_starter_deck(&db, Faction::Verdant);
        let state = GameState::new(&db, d0, d1, 1).unwrap();
        let stats = MatchStats::compute(
            &db,
            &state,
            PlayerId::P0,
            42,
            ProgressionSnapshot::default(),
        );
        let mut vs = VictoryScreenState::new(
            stats,
            Difficulty::Normal,
            crate::screens::MatchMode::QuickAi(Difficulty::Normal),
        );
        assert_eq!(vs.selected_button(), VictoryButton::Rematch);
        vs.move_focus(1);
        assert_eq!(vs.selected_button(), VictoryButton::ContinueCampaign);
        vs.move_focus(1);
        assert_eq!(vs.selected_button(), VictoryButton::BackToMenu);
        vs.move_focus(1);
        assert_eq!(vs.selected_button(), VictoryButton::Rematch);
    }
}

#[cfg(all(feature = "gui", target_os = "android"))]
#[bevy::prelude::bevy_main]
fn main() {
    app::run_app(crate::layout::DeviceFormFactor::Handheld, None);
}
