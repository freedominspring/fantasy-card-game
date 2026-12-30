//! Unified Touch + Xbox/Android/Windows Gamepad + Mouse & Keyboard input layer.
//!
//! Windows gamepads and Android native events share action bindings. Generic
//! controller prompts use the active bindings, including player customizations.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Active input prompt mode shown in the HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Touch,
    Gamepad,
    MouseKeyboard,
}

/// Semantic UI & gameplay actions consumed by every screen and duel view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SemanticUiAction {
    Select,
    Back,
    Inspect,
    PlayCard,
    Target,
    Confirm,
    PassPriority,
    AttackAll,
    NoBlocks,
    ToggleFullControl,
    OpenMenu,
    NavigateUp,
    NavigateDown,
    NavigateLeft,
    NavigateRight,
    CycleZoneNext,
    CycleZonePrev,
    ScrollHandLeft,
    ScrollHandRight,
    /// Direct hand slot selection via keyboard keys 1–9 (0-based index).
    SelectHandSlot(usize),
}

/// Standard Xbox-layout gamepad buttons (rendered with generic glyphs, never trademarked logos).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GamepadButton {
    South,
    East,
    West,
    North,
    LeftBumper,
    RightBumper,
    LeftTrigger,
    RightTrigger,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    Start,
    SelectView,
    LeftStickPress,
    RightStickPress,
}

impl GamepadButton {
    pub fn glyph(self) -> &'static str {
        match self {
            Self::South => "[A]",
            Self::East => "[B]",
            Self::West => "[X]",
            Self::North => "[Y]",
            Self::LeftBumper => "[LB]",
            Self::RightBumper => "[RB]",
            Self::LeftTrigger => "[LT]",
            Self::RightTrigger => "[RT]",
            Self::DpadUp => "[UP]",
            Self::DpadDown => "[DOWN]",
            Self::DpadLeft => "[LEFT]",
            Self::DpadRight => "[RIGHT]",
            Self::Start => "[MENU]",
            Self::SelectView => "[VIEW]",
            Self::LeftStickPress => "[LS]",
            Self::RightStickPress => "[RS]",
        }
    }

    pub fn label(self) -> &'static str {
        let glyph = self.glyph();
        &glyph[1..glyph.len() - 1]
    }
}

/// Events from the platform's controller backend.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RawGamepadEvent {
    Connected { id: u32 },
    Disconnected { id: u32 },
    ButtonPressed(GamepadButton),
    LeftStick { x: f32, y: f32 },
    RightStick { x: f32, y: f32 },
}

/// Raw touch gestures on Android phones and tablets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RawTouchEvent {
    Tap,
    TapTarget,
    DragCardToPlay,
    LongPressInspect,
    SwipeHandLeft,
    SwipeHandRight,
    BackGesture,
}

/// Raw mouse events on Windows desktop (and optional Android mouse).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RawMouseEvent {
    Hover,
    LeftClick,
    LeftClickTarget,
    DragCardToPlay,
    RightClickInspect,
    WheelScroll { delta_y: f32 },
}

/// Raw keyboard keys on Windows desktop (and Android TV / Bluetooth keyboards).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Space,
    Enter,
    Escape,
    KeyA,
    KeyN,
    KeyF,
    Tab,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Digit(u8), // 1..=9
}

/// A stable presentation order also resolves the alternate inspect shortcut
/// on the right stick: prompts prefer the player's chosen face/shoulder button.
pub const EDITABLE_BINDINGS: [(GamepadButton, SemanticUiAction); 10] = {
    use GamepadButton as B;
    use SemanticUiAction as S;
    [
        (B::South, S::Select),
        (B::East, S::Back),
        (B::West, S::PassPriority),
        (B::North, S::Inspect),
        (B::LeftBumper, S::CycleZonePrev),
        (B::RightBumper, S::CycleZoneNext),
        (B::LeftTrigger, S::ScrollHandLeft),
        (B::RightTrigger, S::ScrollHandRight),
        (B::Start, S::OpenMenu),
        (B::SelectView, S::ToggleFullControl),
    ]
};

const FIXED_BINDINGS: [(GamepadButton, SemanticUiAction); 6] = {
    use GamepadButton as B;
    use SemanticUiAction as S;
    [
        (B::DpadUp, S::NavigateUp),
        (B::DpadDown, S::NavigateDown),
        (B::DpadLeft, S::NavigateLeft),
        (B::DpadRight, S::NavigateRight),
        (B::LeftStickPress, S::Target),
        (B::RightStickPress, S::Inspect),
    ]
};

/// Remappable gamepad bindings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GamepadBindings {
    pub map: HashMap<GamepadButton, SemanticUiAction>,
    pub stick_deadzone: f32,
}

impl Default for GamepadBindings {
    fn default() -> Self {
        Self {
            map: EDITABLE_BINDINGS
                .into_iter()
                .chain(FIXED_BINDINGS)
                .collect(),
            stick_deadzone: 0.45,
        }
    }
}

impl GamepadBindings {
    /// Swap the assignment when the requested action is already mapped.
    pub fn rebind(&mut self, button: GamepadButton, action: SemanticUiAction) {
        if let (Some(from), Some(previous)) =
            (self.button_for(action), self.map.get(&button).copied())
        {
            self.map.insert(from, previous);
        }
        self.map.insert(button, action);
    }

    pub fn button_for(&self, action: SemanticUiAction) -> Option<GamepadButton> {
        EDITABLE_BINDINGS
            .iter()
            .chain(&FIXED_BINDINGS)
            .find_map(|&(button, _)| (self.map.get(&button) == Some(&action)).then_some(button))
    }

    /// Validate saved settings independently of gameplay data. Missing or
    /// duplicated assignments could leave a player unable to confirm or exit.
    pub fn valid_layout(&self) -> bool {
        (0.20..=0.80).contains(&self.stick_deadzone)
            && FIXED_BINDINGS
                .iter()
                .all(|(b, a)| self.map.get(b) == Some(a))
            && EDITABLE_BINDINGS.iter().all(|(_, action)| {
                EDITABLE_BINDINGS
                    .iter()
                    .any(|(b, _)| self.map.get(b) == Some(action))
            })
    }

    /// Return a generic glyph label (never trademarked console logos).
    pub fn generic_glyph_for(&self, action: SemanticUiAction) -> Option<&'static str> {
        self.button_for(action).map(GamepadButton::glyph)
    }
}

/// Remappable keyboard shortcuts for Windows desktop play.
#[derive(Debug, Clone)]
pub struct KeyboardBindings {
    pub map: HashMap<KeyCode, SemanticUiAction>,
}

impl Default for KeyboardBindings {
    fn default() -> Self {
        let mut map = HashMap::new();
        map.insert(KeyCode::Space, SemanticUiAction::PassPriority);
        map.insert(KeyCode::Enter, SemanticUiAction::Confirm);
        map.insert(KeyCode::Escape, SemanticUiAction::Back);
        map.insert(KeyCode::KeyA, SemanticUiAction::AttackAll);
        map.insert(KeyCode::KeyN, SemanticUiAction::NoBlocks);
        map.insert(KeyCode::KeyF, SemanticUiAction::ToggleFullControl);
        map.insert(KeyCode::Tab, SemanticUiAction::CycleZoneNext);
        map.insert(KeyCode::ArrowUp, SemanticUiAction::NavigateUp);
        map.insert(KeyCode::ArrowDown, SemanticUiAction::NavigateDown);
        map.insert(KeyCode::ArrowLeft, SemanticUiAction::NavigateLeft);
        map.insert(KeyCode::ArrowRight, SemanticUiAction::NavigateRight);
        for d in 1u8..=9 {
            map.insert(
                KeyCode::Digit(d),
                SemanticUiAction::SelectHandSlot((d - 1) as usize),
            );
        }
        Self { map }
    }
}

impl KeyboardBindings {
    pub fn rebind(&mut self, key: KeyCode, action: SemanticUiAction) {
        self.map.insert(key, action);
    }
}

/// Interactive UI zones cycled by bumpers (LB/RB) or Tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiZone {
    Hand,
    PlayerBoard,
    OpponentBoard,
    Stack,
    ActionBar,
}

impl UiZone {
    const ORDER: [UiZone; 5] = [
        UiZone::Hand,
        UiZone::PlayerBoard,
        UiZone::OpponentBoard,
        UiZone::Stack,
        UiZone::ActionBar,
    ];

    pub fn next(self) -> Self {
        let idx = Self::ORDER.iter().position(|&z| z == self).unwrap_or(0);
        Self::ORDER[(idx + 1) % Self::ORDER.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ORDER.iter().position(|&z| z == self).unwrap_or(0);
        Self::ORDER[(idx + Self::ORDER.len() - 1) % Self::ORDER.len()]
    }
}

/// Visible focus-ring cursor for controller and keyboard navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusTarget {
    pub zone: UiZone,
    pub index: usize,
    pub visible: bool,
}

impl Default for FocusTarget {
    fn default() -> Self {
        Self {
            zone: UiZone::Hand,
            index: 0,
            visible: false,
        }
    }
}

/// Stateful input router handling hot-plugging, auto-switching prompts, remapping, and focus ring.
#[derive(Debug, Clone)]
pub struct InputRouter {
    pub mode: InputMode,
    pub connected_gamepads: Vec<u32>,
    pub bindings: GamepadBindings,
    pub keyboard: KeyboardBindings,
    pub focus: FocusTarget,
}

impl Default for InputRouter {
    fn default() -> Self {
        Self {
            mode: InputMode::Touch,
            connected_gamepads: Vec::new(),
            bindings: GamepadBindings::default(),
            keyboard: KeyboardBindings::default(),
            focus: FocusTarget::default(),
        }
    }
}

impl InputRouter {
    pub fn handle_gamepad(&mut self, event: RawGamepadEvent) -> Option<SemanticUiAction> {
        match event {
            RawGamepadEvent::Connected { id } => {
                if !self.connected_gamepads.contains(&id) {
                    self.connected_gamepads.push(id);
                }
                self.mode = InputMode::Gamepad;
                self.focus.visible = true;
                None
            }
            RawGamepadEvent::Disconnected { id } => {
                self.connected_gamepads.retain(|&g| g != id);
                if self.connected_gamepads.is_empty() {
                    self.mode = InputMode::Touch;
                    self.focus.visible = false;
                }
                None
            }
            RawGamepadEvent::ButtonPressed(btn) => {
                self.mode = InputMode::Gamepad;
                self.focus.visible = true;
                self.bindings.map.get(&btn).copied()
            }
            RawGamepadEvent::LeftStick { x, y } => {
                let dz = self.bindings.stick_deadzone;
                if x.abs() < dz && y.abs() < dz {
                    return None;
                }
                self.mode = InputMode::Gamepad;
                self.focus.visible = true;
                if x.abs() >= y.abs() {
                    Some(if x > 0.0 {
                        SemanticUiAction::NavigateRight
                    } else {
                        SemanticUiAction::NavigateLeft
                    })
                } else {
                    Some(if y > 0.0 {
                        SemanticUiAction::NavigateUp
                    } else {
                        SemanticUiAction::NavigateDown
                    })
                }
            }
            RawGamepadEvent::RightStick { y, .. } => {
                if !y.is_finite() || y.abs() <= self.bindings.stick_deadzone {
                    return None;
                }
                self.mode = InputMode::Gamepad;
                self.focus.visible = true;
                Some(if y > 0. {
                    SemanticUiAction::ScrollHandLeft
                } else {
                    SemanticUiAction::ScrollHandRight
                })
            }
        }
    }

    pub fn handle_touch(&mut self, event: RawTouchEvent) -> SemanticUiAction {
        self.mode = InputMode::Touch;
        self.focus.visible = false;
        match event {
            RawTouchEvent::Tap => SemanticUiAction::Select,
            RawTouchEvent::TapTarget => SemanticUiAction::Target,
            RawTouchEvent::DragCardToPlay => SemanticUiAction::PlayCard,
            RawTouchEvent::LongPressInspect => SemanticUiAction::Inspect,
            RawTouchEvent::SwipeHandLeft => SemanticUiAction::ScrollHandLeft,
            RawTouchEvent::SwipeHandRight => SemanticUiAction::ScrollHandRight,
            RawTouchEvent::BackGesture => SemanticUiAction::Back,
        }
    }

    pub fn handle_mouse(&mut self, event: RawMouseEvent) -> Option<SemanticUiAction> {
        self.mode = InputMode::MouseKeyboard;
        self.focus.visible = false;
        match event {
            RawMouseEvent::Hover => None,
            RawMouseEvent::LeftClick => Some(SemanticUiAction::Select),
            RawMouseEvent::LeftClickTarget => Some(SemanticUiAction::Target),
            RawMouseEvent::DragCardToPlay => Some(SemanticUiAction::PlayCard),
            RawMouseEvent::RightClickInspect => Some(SemanticUiAction::Inspect),
            RawMouseEvent::WheelScroll { delta_y } => {
                if delta_y > 0.0 {
                    Some(SemanticUiAction::ScrollHandRight)
                } else if delta_y < 0.0 {
                    Some(SemanticUiAction::ScrollHandLeft)
                } else {
                    None
                }
            }
        }
    }

    pub fn handle_key(&mut self, key: KeyCode) -> Option<SemanticUiAction> {
        self.mode = InputMode::MouseKeyboard;
        if matches!(
            key,
            KeyCode::Tab
                | KeyCode::ArrowUp
                | KeyCode::ArrowDown
                | KeyCode::ArrowLeft
                | KeyCode::ArrowRight
        ) {
            self.focus.visible = true;
        }
        self.keyboard.map.get(&key).copied()
    }

    pub fn apply_focus_navigation(&mut self, action: SemanticUiAction, zone_item_count: usize) {
        match action {
            SemanticUiAction::CycleZoneNext | SemanticUiAction::NavigateUp => {
                self.focus.zone = self.focus.zone.next();
                self.focus.index = 0;
            }
            SemanticUiAction::CycleZonePrev | SemanticUiAction::NavigateDown => {
                self.focus.zone = self.focus.zone.prev();
                self.focus.index = 0;
            }
            SemanticUiAction::NavigateRight | SemanticUiAction::ScrollHandRight => {
                if zone_item_count > 0 {
                    self.focus.index = (self.focus.index + 1) % zone_item_count;
                }
            }
            SemanticUiAction::NavigateLeft | SemanticUiAction::ScrollHandLeft => {
                if zone_item_count > 0 {
                    self.focus.index = (self.focus.index + zone_item_count - 1) % zone_item_count;
                }
            }
            SemanticUiAction::SelectHandSlot(slot) => {
                self.focus.zone = UiZone::Hand;
                self.focus.index = slot;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamepad_touch_and_mouse_keyboard_all_map_and_switch_modes() {
        let mut router = InputRouter::default();
        assert_eq!(router.mode, InputMode::Touch);

        // Hot-plug Xbox controller -> Gamepad mode with visible focus ring
        router.handle_gamepad(RawGamepadEvent::Connected { id: 1 });
        assert_eq!(router.mode, InputMode::Gamepad);
        assert!(router.focus.visible);
        assert_eq!(
            router.handle_gamepad(RawGamepadEvent::ButtonPressed(GamepadButton::South)),
            Some(SemanticUiAction::Select)
        );
        assert_eq!(
            router.handle_gamepad(RawGamepadEvent::RightStick { x: 0., y: -0.8 }),
            Some(SemanticUiAction::ScrollHandRight)
        );
        assert_eq!(
            router.handle_gamepad(RawGamepadEvent::ButtonPressed(
                GamepadButton::RightStickPress
            )),
            Some(SemanticUiAction::Inspect)
        );
        assert_eq!(
            router.handle_gamepad(RawGamepadEvent::LeftStick { x: 0.1, y: -0.2 }),
            None
        );

        // Mouse & Keyboard on Windows -> switches to MouseKeyboard mode
        assert_eq!(
            router.handle_mouse(RawMouseEvent::RightClickInspect),
            Some(SemanticUiAction::Inspect)
        );
        assert_eq!(router.mode, InputMode::MouseKeyboard);
        assert_eq!(
            router.handle_key(KeyCode::Space),
            Some(SemanticUiAction::PassPriority)
        );
        assert_eq!(
            router.handle_key(KeyCode::KeyA),
            Some(SemanticUiAction::AttackAll)
        );
        assert_eq!(
            router.handle_key(KeyCode::KeyN),
            Some(SemanticUiAction::NoBlocks)
        );
        assert_eq!(
            router.handle_key(KeyCode::KeyF),
            Some(SemanticUiAction::ToggleFullControl)
        );
        assert_eq!(
            router.handle_key(KeyCode::Digit(3)),
            Some(SemanticUiAction::SelectHandSlot(2))
        );

        // Touch gesture -> switches back to Touch mode
        assert_eq!(
            router.handle_touch(RawTouchEvent::DragCardToPlay),
            SemanticUiAction::PlayCard
        );
        assert_eq!(router.mode, InputMode::Touch);
    }

    #[test]
    fn remapping_hotplug_disconnect_and_focus_zone_cycling_work() {
        let mut router = InputRouter::default();
        router.handle_gamepad(RawGamepadEvent::Connected { id: 7 });

        router
            .bindings
            .rebind(GamepadButton::West, SemanticUiAction::AttackAll);
        assert_eq!(
            router.handle_gamepad(RawGamepadEvent::ButtonPressed(GamepadButton::West)),
            Some(SemanticUiAction::AttackAll)
        );
        assert_eq!(
            router
                .bindings
                .generic_glyph_for(SemanticUiAction::AttackAll),
            Some("[X]")
        );

        router
            .keyboard
            .rebind(KeyCode::KeyA, SemanticUiAction::Confirm);
        assert_eq!(
            router.handle_key(KeyCode::KeyA),
            Some(SemanticUiAction::Confirm)
        );

        router.apply_focus_navigation(SemanticUiAction::NavigateRight, 5);
        assert_eq!(router.focus.index, 1);
        router.apply_focus_navigation(SemanticUiAction::CycleZoneNext, 5);
        assert_eq!(router.focus.zone, UiZone::PlayerBoard);

        router.handle_gamepad(RawGamepadEvent::Disconnected { id: 7 });
        assert_eq!(router.mode, InputMode::Touch);
        assert!(!router.focus.visible);
    }

    #[test]
    fn every_controller_swap_is_reversible_and_updates_prompts() {
        let defaults = GamepadBindings::default();
        for &(target, old) in &EDITABLE_BINDINGS {
            for &(from, action) in &EDITABLE_BINDINGS {
                let mut layout = defaults.clone();
                layout.rebind(target, action);
                assert!(layout.valid_layout());
                assert_eq!(layout.button_for(action), Some(target));
                assert_eq!(layout.generic_glyph_for(action), Some(target.glyph()));
                assert_eq!(layout.button_for(old), Some(from));
                layout.rebind(from, action);
                assert_eq!(layout, defaults);
            }
        }
    }
}
