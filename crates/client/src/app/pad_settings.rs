//! The controller editor is independent of the player save. A bad binding
//! file must never prevent access to the game, collection or settings.
use super::*;
use crate::input::{
    GamepadBindings, GamepadButton as Pad, SemanticUiAction as Intent, EDITABLE_BINDINGS,
};
use bevy::ui::FocusPolicy;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use theater::{Art, ButtonSpring};

#[derive(Default)]
pub(super) struct Editor {
    pub(super) open: bool,
    page: Page,
    notice: Option<String>,
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
enum Page {
    #[default]
    Layout,
    Pick(Intent),
    Swap(Intent, Pad),
    Reset,
}

impl Editor {
    pub(super) fn capturing(&self) -> bool {
        self.open && matches!(self.page, Page::Pick(_))
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Action {
    Open,
    Edit(Intent),
    Choose(Pad),
    Deadzone(i8),
    Reset,
    Accept,
    Back,
}

fn path() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    PlayerProfile::default_save_path().map(|p| p.with_file_name("controller.json"))
}

fn load(path: &Path) -> Option<GamepadBindings> {
    let layout: GamepadBindings = serde_json::from_reader(fs::File::open(path).ok()?).ok()?;
    layout.valid_layout().then_some(layout)
}

pub(super) fn load_router() -> InputRouter {
    InputRouter {
        bindings: path().as_deref().and_then(load).unwrap_or_default(),
        ..default()
    }
}

fn save(layout: &GamepadBindings, path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = path.with_extension(format!("{}.{}.tmp", std::process::id(), nonce));
    let mut file = fs::File::create_new(&temp)?;
    let write = || -> io::Result<()> {
        let json = serde_json::to_vec_pretty(layout).map_err(io::Error::other)?;
        file.write_all(&json)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    };
    let result = write();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn apply(app: &mut GameAppState, layout: GamepadBindings, message: String) {
    let saved = path().is_some_and(|p| save(&layout, &p).is_ok());
    app.input_router.bindings = layout;
    app.pad_settings.notice = Some(if saved || cfg!(test) {
        message
    } else {
        "Couldn’t save. Changes apply for this session.".into()
    });
}

/// Capture the next raw pad button before resolving its *old* action.
/// The preview still uses the old bindings, so Back always cancels a swap.
pub(super) fn capture(app: &mut GameAppState, button: Pad) -> bool {
    if !app.pad_settings.capturing()
        || app.screen != AppScreen::MainMenu
        || !app.show_settings
        || app.tutorial_open
    {
        return false;
    }
    let action = if button == Pad::RightStickPress {
        Action::Back
    } else if EDITABLE_BINDINGS.iter().any(|&(b, _)| b == button) {
        Action::Choose(button)
    } else {
        return false;
    };
    app.input_router.mode = InputMode::Gamepad;
    app.nav.visible = true;
    handle(app, action);
    true
}

pub(super) fn handle(app: &mut GameAppState, action: Action) {
    if app.screen != AppScreen::MainMenu || !app.show_settings || app.tutorial_open {
        return;
    }
    if !app.pad_settings.open && !matches!(action, Action::Open) {
        return;
    }
    let layout = &app.input_router.bindings;
    let mut focus = None;
    app.pad_settings.notice = None;
    let page = match (app.pad_settings.page, action) {
        (_, Action::Open) => {
            app.pad_settings.open = true;
            Page::Layout
        }
        (Page::Layout, Action::Edit(intent))
            if EDITABLE_BINDINGS.iter().any(|&(_, a)| a == intent) =>
        {
            Page::Pick(intent)
        }
        (Page::Pick(intent), Action::Choose(button))
            if EDITABLE_BINDINGS.iter().any(|&(b, _)| b == button) =>
        {
            if layout.button_for(intent) == Some(button) {
                focus = Some(Action::Edit(intent));
                Page::Layout
            } else {
                Page::Swap(intent, button)
            }
        }
        (Page::Swap(intent, button), Action::Accept) => {
            let mut next = layout.clone();
            next.rebind(button, intent);
            if !next.valid_layout() {
                return;
            }
            apply(
                app,
                next,
                format!("Saved   ·   {}   {}", button.glyph(), title(intent)),
            );
            focus = Some(Action::Edit(intent));
            Page::Layout
        }
        (Page::Layout, Action::Deadzone(delta)) => {
            let mut next = layout.clone();
            let percent = (next.stick_deadzone * 100.).round() as i16;
            next.stick_deadzone = (percent + i16::from(delta)).clamp(20, 80) as f32 / 100.;
            if next == *layout {
                return;
            }
            apply(
                app,
                next,
                "Increase the dead zone if the stick drifts.".into(),
            );
            focus = Some(action);
            Page::Layout
        }
        (Page::Layout, Action::Reset) => Page::Reset,
        (Page::Reset, Action::Accept) => {
            apply(
                app,
                GamepadBindings::default(),
                "Default controls restored.".into(),
            );
            Page::Layout
        }
        (Page::Layout, Action::Back) => {
            app.pad_settings.open = false;
            focus = Some(Action::Open);
            Page::Layout
        }
        (Page::Pick(intent) | Page::Swap(intent, _), Action::Back) => {
            focus = Some(Action::Edit(intent));
            Page::Layout
        }
        (Page::Reset, Action::Back) => {
            focus = Some(Action::Reset);
            Page::Layout
        }
        _ => return,
    };
    app.pad_settings.page = page;
    app.nav.key = focus.map(|a| format!("{:?}#0", UiAction::Pad(a)));
    app.nav.follow = true;
    app.dirty = true;
}

fn title(intent: Intent) -> &'static str {
    match intent {
        Intent::Select => "Select",
        Intent::Back => "Back",
        Intent::PassPriority => "Pass",
        Intent::Inspect => "Inspect",
        Intent::CycleZonePrev => "Previous",
        Intent::CycleZoneNext => "Next",
        Intent::ScrollHandLeft => "Scroll up",
        Intent::ScrollHandRight => "Scroll down",
        Intent::OpenMenu => "Menu",
        Intent::ToggleFullControl => "Auto-pass",
        _ => "Control",
    }
}

fn description(intent: Intent) -> &'static str {
    match intent {
        Intent::Select => "Confirm choices, play cards and add or swap cards in a deck.",
        Intent::Back => "Cancel a choice or return to the previous screen.",
        Intent::PassPriority => {
            "Pass in battle. Remove a card in the collection or build a new deck."
        }
        Intent::Inspect => "Zoom in on a card. Press again to close.",
        Intent::CycleZonePrev | Intent::CycleZoneNext => {
            "Jump between groups or turn a page in your collection."
        }
        Intent::ScrollHandLeft | Intent::ScrollHandRight => {
            "Scroll a long menu or a crowded board."
        }
        Intent::OpenMenu => "Open the duel menu or save a copy of your deck.",
        Intent::ToggleFullControl => {
            "Toggle automatic passing or switch between your deck and collection."
        }
        _ => "",
    }
}

const GOLD: Color = Color::srgb(0.97, 0.82, 0.54);
const IVORY: Color = Color::srgb(1., 0.96, 0.84);
const SEA: Color = Color::srgb(0.54, 0.93, 0.85);

fn text(p: &mut ChildBuilder, s: impl Into<String>, font: &Handle<Font>, size: f32, color: Color) {
    p.spawn((
        Text::new(s.into()),
        TextFont {
            font: font.clone(),
            font_size: size,
            ..default()
        },
        TextLayout::new_with_justify(JustifyText::Center),
        TextColor(color),
        FocusPolicy::Pass,
    ));
}

fn row(p: &mut ChildBuilder, f: impl FnOnce(&mut ChildBuilder)) {
    p.spawn(Node {
        width: Val::Percent(100.),
        flex_shrink: 0.,
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        ..default()
    })
    .with_children(f);
}

fn tile(p: &mut ChildBuilder, art: &Art, key: Option<Pad>, label: &str, action: Action) {
    let primary = matches!(action, Action::Accept);
    let width = if matches!(action, Action::Deadzone(_)) {
        17.
    } else {
        48.5
    };
    let base = if primary {
        Color::srgb(0.07, 0.42, 0.38)
    } else {
        Color::srgb(0.05, 0.14, 0.20)
    };
    p.spawn((
        Button,
        UiAction::Pad(action),
        ButtonSpring::new(base),
        Node {
            width: Val::Percent(width),
            min_height: Val::Px(46.),
            column_gap: Val::Px(6.),
            padding: UiRect::axes(Val::Px(5.), Val::Px(4.)),
            border: UiRect::all(Val::Px(1.)),
            align_items: AlignItems::Center,
            justify_content: if key.is_some() {
                JustifyContent::FlexStart
            } else {
                JustifyContent::Center
            },
            ..default()
        },
        BackgroundColor(base),
        BorderColor(if primary { GOLD } else { GOLD.with_alpha(0.55) }),
        BorderRadius::all(Val::Px(6.)),
    ))
    .with_children(|button| {
        if let Some(key) = key {
            let tint = match key {
                Pad::South => Color::srgb(0.46, 0.91, 0.52),
                Pad::East => Color::srgb(1., 0.47, 0.42),
                Pad::West => Color::srgb(0.47, 0.79, 1.),
                Pad::North => Color::srgb(1., 0.84, 0.28),
                _ => IVORY,
            };
            let wide = key.label().len() > 2;
            button
                .spawn((
                    Node {
                        width: Val::Px(if wide { 40. } else { 28. }),
                        height: Val::Px(28.),
                        flex_shrink: 0.,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        border: UiRect::all(Val::Px(1.5)),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.028, 0.06, 0.09)),
                    BorderColor(tint),
                    BorderRadius::all(Val::Px(if key.label().len() == 1 { 16. } else { 5. })),
                    FocusPolicy::Pass,
                ))
                .with_children(|badge| {
                    text(
                        badge,
                        key.label(),
                        &art.body,
                        if wide { 10. } else { 14. },
                        tint,
                    )
                });
        }
        text(button, label, &art.body, 14., IVORY);
    });
}

pub(super) fn build(col: &mut ChildBuilder, app: &GameAppState, art: &Art) {
    let layout = &app.input_router.bindings;
    let heading = |col: &mut ChildBuilder, s: &str| text(col, s, &art.serif, 26., GOLD);
    let hint = |col: &mut ChildBuilder, s: &str| text(col, s, &art.body, 14., SEA);
    let confirm = |col: &mut ChildBuilder, label| {
        row(col, |r| {
            tile(r, art, None, label, Action::Accept);
            tile(r, art, None, "Cancel", Action::Back);
        })
    };
    match app.pad_settings.page {
        Page::Layout | Page::Pick(_) => {
            let picking = if let Page::Pick(intent) = app.pad_settings.page {
                heading(col, &format!("Assign {}", title(intent)));
                text(col, description(intent), &art.body, 14., IVORY);
                hint(col, "Press a button or tap it below to preview the swap.");
                true
            } else {
                heading(col, "Controller");
                hint(
                    col,
                    app.pad_settings
                        .notice
                        .as_deref()
                        .unwrap_or("Choose an action to change its button."),
                );
                false
            };
            for pair in EDITABLE_BINDINGS.chunks(2) {
                row(col, |r| {
                    for &(button, intent) in pair {
                        if picking {
                            if let Some(&current) = layout.map.get(&button) {
                                tile(r, art, Some(button), title(current), Action::Choose(button));
                            }
                        } else {
                            tile(
                                r,
                                art,
                                layout.button_for(intent),
                                title(intent),
                                Action::Edit(intent),
                            );
                        }
                    }
                });
            }
            if picking {
                row(col, |r| {
                    tile(r, art, None, "Cancel", Action::Back);
                    text(r, "RS to cancel", &art.body, 13., IVORY);
                });
            } else {
                row(col, |r| {
                    tile(r, art, None, "−", Action::Deadzone(-5));
                    text(
                        r,
                        format!("Stick dead zone   {:.0}%", layout.stick_deadzone * 100.),
                        &art.body,
                        14.,
                        IVORY,
                    );
                    tile(r, art, None, "+", Action::Deadzone(5));
                });
                row(col, |r| {
                    tile(r, art, None, "Restore defaults", Action::Reset);
                    tile(r, art, None, "Done", Action::Back);
                });
                text(
                    col,
                    "D-pad moves focus. LS lists moves. RS inspects.",
                    &art.body,
                    13.,
                    SEA,
                );
            }
        }
        Page::Swap(intent, button) => {
            heading(col, "Swap buttons?");
            if let (Some(&other), Some(old)) = (layout.map.get(&button), layout.button_for(intent))
            {
                for (new_button, new_intent) in [(button, intent), (old, other)] {
                    text(
                        col,
                        format!("{}   {}", new_button.glyph(), title(new_intent)),
                        &art.body,
                        19.,
                        IVORY,
                    );
                }
            }
            hint(col, "Your current buttons work until you save.");
            confirm(col, "Save swap");
        }
        Page::Reset => {
            heading(col, "Restore defaults?");
            hint(col, "This resets all buttons and the stick dead zone.");
            confirm(col, "Restore");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{focus, harness, pad, st};
    use super::*;

    #[test]
    fn controller_can_preview_cancel_and_confirm_swaps_then_restore_defaults() {
        let mut app = harness();
        let select = |app: &mut App, action| {
            focus(app, UiAction::Pad(action), true);
            pad(app, GamepadButton::South);
        };
        focus(&mut app, UiAction::ToggleSettings, true);
        pad(&mut app, GamepadButton::South);
        select(&mut app, Action::Open);
        select(&mut app, Action::Edit(Intent::Back));
        pad(&mut app, GamepadButton::RightThumb);
        assert_eq!(st(&mut app).pad_settings.page, Page::Layout);
        select(&mut app, Action::Edit(Intent::PassPriority));
        assert!(st(&mut app).pad_settings.capturing());
        pad(&mut app, GamepadButton::North);
        assert_eq!(
            st(&mut app).pad_settings.page,
            Page::Swap(Intent::PassPriority, Pad::North)
        );
        pad(&mut app, GamepadButton::East);
        assert_eq!(
            st(&mut app).input_router.bindings,
            GamepadBindings::default()
        );

        // A new Confirm button only takes over once Save is explicitly chosen.
        select(&mut app, Action::Edit(Intent::Select));
        pad(&mut app, GamepadButton::West);
        select(&mut app, Action::Accept);
        assert_eq!(
            st(&mut app)
                .input_router
                .bindings
                .button_for(Intent::Select),
            Some(Pad::West)
        );
        focus(&mut app, UiAction::Pad(Action::Deadzone(5)), true);
        pad(&mut app, GamepadButton::West);
        assert_eq!(st(&mut app).input_router.bindings.stick_deadzone, 0.50);
        focus(&mut app, UiAction::Pad(Action::Reset), true);
        pad(&mut app, GamepadButton::West);
        assert_eq!(st(&mut app).pad_settings.page, Page::Reset);
        pad(&mut app, GamepadButton::West);
        assert_eq!(
            st(&mut app).input_router.bindings,
            GamepadBindings::default()
        );
        pad(&mut app, GamepadButton::East);
        assert!(!st(&mut app).pad_settings.open);
        assert!(st(&mut app).show_settings);
    }

    #[test]
    fn settings_reload_and_corruption_cannot_lock_out_navigation() {
        let path = std::env::temp_dir().join(format!("fcg-pad-test-{}.json", std::process::id()));
        assert!(super::path().is_none());
        let mut bindings = GamepadBindings {
            stick_deadzone: 0.3,
            ..default()
        };
        bindings.rebind(Pad::West, Intent::Inspect);
        save(&bindings, &path).unwrap();
        assert_eq!(load(&path).unwrap(), bindings);
        bindings.map.insert(Pad::East, Intent::Select);
        save(&bindings, &path).unwrap();
        assert!(load(&path).is_none());
        bindings = GamepadBindings::default();
        bindings.map.remove(&Pad::DpadUp);
        save(&bindings, &path).unwrap();
        assert!(load(&path).is_none());
        bindings = GamepadBindings {
            stick_deadzone: 1.0,
            ..default()
        };
        save(&bindings, &path).unwrap();
        assert!(load(&path).is_none());
        fs::write(&path, b"{bad").unwrap();
        assert!(load(&path).is_none());
        fs::remove_file(path).unwrap();
    }
}
