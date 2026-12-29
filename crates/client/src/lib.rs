//! Android-capable graphical client stub for Fantasy Card Game.
//!
//! Recommended engine options (both compile to `aarch64-linux-android` while sharing
//! `fcg-core`, `fcg-progression`, `fcg-ai`, and `fcg-net`):
//! - **macroquad** + `cargo-apk`: fastest iteration, tiny APK size, simple 2D sprite & touch rendering.
//! - **Bevy** + `xbuild` / `cargo-mobile2`: rich ECS animation timelines (0.15s tap rotation,
//!   Day/Night lighting transitions, wax-seal booster opening) and responsive mobile UI.

pub mod input;
pub mod layout;
pub mod platform;

use crate::input::InputRouter;
use crate::layout::{DeviceFormFactor, LayoutSpec};
use fcg_core::card::CardDatabase;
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

    /// Synchronize highlights, auto-tap preview, and drained animation events from the engine.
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fcg_core::card::Faction;
    use fcg_core::deck::build_starter_deck;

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
}
