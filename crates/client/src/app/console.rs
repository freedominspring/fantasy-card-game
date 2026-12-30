//! Controller presentation and the guarded in-match menu. The legend uses
//! the live bindings and currently focused action, including after a swap.
use super::*;
use bevy::ui::FocusPolicy;
use theater::Art;

const GOLD: Color = Color::srgb(0.98, 0.81, 0.52);
const PEARL: Color = Color::srgb(0.98, 0.96, 0.89);
const MINT: Color = Color::srgb(0.49, 0.99, 0.88);
const NIGHT: Color = Color::srgba(0.025, 0.066, 0.096, 0.97);

impl GameAppState {
    pub(super) fn controller_mode(&self) -> bool {
        self.input_router.mode == InputMode::Gamepad
    }
}

pub(super) fn sync_connections(app: &mut GameAppState, pads: &Query<(Entity, &Gamepad)>) {
    // Reconcile the live set. A controller plugged in before the app started
    // is just as useful as one connected after the first frame.
    let ids: Vec<_> = pads.iter().map(|(e, _)| e.index()).collect();
    let was_connected = !app.input_router.connected_gamepads.is_empty();
    for &id in &ids {
        if !app.input_router.connected_gamepads.contains(&id) {
            app.input_router
                .handle_gamepad(RawGamepadEvent::Connected { id });
            app.nav.visible = true;
            app.nav.follow = true;
            if !app.nav.inspecting {
                app.hovered_card = None;
            }
        }
    }
    app.input_router
        .connected_gamepads
        .retain(|id| ids.contains(id));
    if was_connected && ids.is_empty() {
        app.input_router.focus.visible = false;
        if app.controller_mode() {
            app.nav.visible = false;
            app.input_router.mode = if app.form_factor == DeviceFormFactor::Handheld {
                InputMode::Touch
            } else {
                InputMode::MouseKeyboard
            };
        }
    }
}

pub(super) fn footer_height(app: &GameAppState) -> f32 {
    if !app.controller_mode() {
        return 0.;
    }
    let size = app.safe_bounds().size();
    if size.x < 760. && size.y > 460. {
        68.
    } else if size.y < 440. {
        34.
    } else {
        50.
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MatchMenu {
    Options,
    Leave,
    Concede,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MenuAction {
    Resume,
    Moves,
    Leave,
    Concede,
    Cancel,
    Confirm,
}

pub(super) fn open_match_menu(app: &mut GameAppState, page: MatchMenu) {
    app.match_menu = Some(page);
    app.hovered_card = None;
    app.nav.inspecting = false;
    // Preserve the original board focus when we first open the menu.
    navigation::sync(app);
    app.nav.key = None;
    app.nav.follow = true;
    app.dirty = true;
}

pub(super) fn menu_action(app: &mut GameAppState, action: MenuAction) {
    let Some(page) = app.match_menu else { return };
    use MenuAction as M;
    match (page, action) {
        (MatchMenu::Options, M::Leave) => return open_match_menu(app, MatchMenu::Leave),
        (MatchMenu::Options, M::Concede) => return open_match_menu(app, MatchMenu::Concede),
        (MatchMenu::Options, M::Moves) => {
            app.match_menu = None;
            open_all_legal_moves(app);
            app.nav.key = None;
        }
        (MatchMenu::Leave, M::Confirm) => {
            if app.lan.is_connecting_or_connected() || app.lan.is_host {
                app.leave_lan("Disconnected from LAN session.".into());
            }
            app.cinema.clear();
            app.picker = None;
            app.match_state = None;
            app.screen = AppScreen::MainMenu;
        }
        (MatchMenu::Concede, M::Confirm) => apply_local_player_action(app, Action::Concede),
        (_, M::Cancel | M::Resume) => {}
        _ => return,
    }
    app.match_menu = None;
    app.dirty = true;
}

fn text(
    b: &mut ChildBuilder,
    font: &Handle<Font>,
    value: impl Into<String>,
    size: f32,
    color: Color,
) {
    b.spawn((
        Text::new(value.into()),
        TextFont {
            font: font.clone(),
            font_size: size,
            ..default()
        },
        TextColor(color),
        FocusPolicy::Pass,
    ));
}

pub(super) fn match_menu(
    parent: &mut ChildBuilder,
    app: &GameAppState,
    art: &Art,
    page: MatchMenu,
) {
    let lan = matches!(app.match_mode, MatchMode::LanHost | MatchMode::LanGuest);
    let short = app.ui_bounds().height() < 380.;
    let (title, description) = match page {
        MatchMenu::Options if lan => ("Duel menu", "The LAN match is still live."),
        MatchMenu::Options => ("Duel paused", "Your opponent will wait."),
        MatchMenu::Concede => ("Concede this duel?", "Your opponent will win this match."),
        MatchMenu::Leave if lan => (
            "Leave this duel?",
            "You will disconnect from the other player.",
        ),
        MatchMenu::Leave => ("Leave this duel?", "You cannot return to this match."),
    };
    parent
        .spawn((
            Node {
                width: Val::Percent(96.),
                max_width: Val::Px(484.),
                max_height: Val::Percent(99.),
                overflow: Overflow::scroll_y(),
                padding: UiRect::all(Val::Px(if short { 10. } else { 24. })),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(if short { 4. } else { 10. }),
                border: UiRect::all(Val::Px(1.5)),
                ..default()
            },
            BorderRadius::all(Val::Px(12.)),
            BorderColor(GOLD),
            BackgroundColor(NIGHT),
            navigation::ScrollArea(1),
            navigation::saved_scroll(app, 1),
        ))
        .with_children(|b| {
            text(b, &art.serif, title, if short { 23. } else { 32. }, GOLD);
            text(
                b,
                &art.body,
                description,
                if short { 13. } else { 16. },
                PEARL,
            );
            let mut option = |label: &str, action, bg| {
                b.spawn((
                    Button,
                    UiAction::Menu(action),
                    theater::ButtonSpring::new(bg),
                    Node {
                        width: Val::Percent(99.),
                        min_height: Val::Px(if short { 34. } else { 49. }),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border: UiRect::all(Val::Px(1.)),
                        ..default()
                    },
                    BorderColor(GOLD.with_alpha(0.6)),
                    BorderRadius::all(Val::Px(6.)),
                    BackgroundColor(bg),
                ))
                .with_children(|c| text(c, &art.body, label, if short { 14. } else { 18. }, PEARL));
            };
            let teal = Color::srgb(0.06, 0.46, 0.40);
            let danger = Color::srgb(0.52, 0.16, 0.12);
            if page == MatchMenu::Options {
                option("Resume", MenuAction::Resume, teal);
                option(
                    "All moves",
                    MenuAction::Moves,
                    Color::srgb(0.13, 0.28, 0.36),
                );
                option("Concede", MenuAction::Concede, danger);
                option(
                    "Leave duel",
                    MenuAction::Leave,
                    Color::srgb(0.20, 0.24, 0.30),
                );
            } else {
                option("Keep playing", MenuAction::Cancel, teal);
                option(
                    if page == MatchMenu::Leave {
                        "Leave duel"
                    } else {
                        "Concede"
                    },
                    MenuAction::Confirm,
                    danger,
                );
            }
        });
}

type Hint = (FcgGamepadButton, &'static str);

fn hints(app: &GameAppState, focused: Option<&UiAction>) -> Vec<Hint> {
    use SemanticUiAction as S;
    if app.pad_settings.capturing() {
        return vec![(FcgGamepadButton::RightStickPress, "Cancel")];
    }
    let mut out = Vec::new();
    let mut push = |input, label| {
        if let Some(btn) = app.input_router.bindings.button_for(input) {
            out.push((btn, label));
        }
    };
    if app.nav.inspecting {
        push(S::Back, "Close");

        return out;
    }
    let deck = |input| decks::shortcut_label(app, input, focused);
    let select = match focused {
        Some(UiAction::PlayHandCard(_)) => "Play",
        Some(UiAction::PickerChoose(_)) => "Choose",
        Some(UiAction::Menu(MenuAction::Resume)) => "Resume",
        Some(UiAction::SelectChapter(_)) => "Chapter",
        Some(UiAction::StartMatch(_) | UiAction::StartCampaignBattle { .. }) => "Play",
        Some(UiAction::OpenCollection) => "Decks",
        Some(UiAction::InspectCard(_)) => "Inspect",
        _ => "Select",
    };
    push(S::Select, deck(S::Select).unwrap_or(select));
    let home = app.screen == AppScreen::MainMenu && !app.show_settings && !app.tutorial_open;
    if !home {
        push(
            S::Back,
            if app.screen == AppScreen::Match
                && app.match_menu.is_none()
                && app.picker.is_none()
                && !app.tutorial_open
            {
                "Menu"
            } else {
                "Back"
            },
        );
    }
    if app.tutorial_open || app.match_menu.is_some() {
        return out;
    }
    if home {
        push(S::PassPriority, "Decks");
        push(S::OpenMenu, "Settings");
        return out;
    }
    if app.picker.is_none() && app.screen == AppScreen::Match {
        let discard = if app.match_mode == MatchMode::LanGuest {
            app.lan.guest_view.as_ref().map(|v| v.phase)
        } else {
            app.match_state.as_ref().map(|v| v.phase)
        } == Some(fcg_core::state::Phase::CloseDiscard);
        push(S::PassPriority, if discard { "Discard" } else { "Pass" });
    } else if let Some(label) = deck(S::PassPriority) {
        push(S::PassPriority, label);
    }
    if focused.and_then(|a| navigation::card_for(app, a)).is_some() {
        push(S::Inspect, "Inspect");
    }
    if app.screen == AppScreen::Match && app.picker.is_none() {
        push(S::CycleZoneNext, "Next zone");
        push(S::Target, "Moves");
        push(
            S::ToggleFullControl,
            if app.auto_pass {
                "Auto off"
            } else {
                "Auto pass"
            },
        );
    } else {
        for input in [
            S::OpenMenu,
            S::ToggleFullControl,
            S::CycleZonePrev,
            S::CycleZoneNext,
        ] {
            if let Some(label) = deck(input) {
                push(input, label);
            }
        }
    }
    out
}

#[derive(Component)]
pub(super) struct Footer;
#[derive(Default)]
pub(super) struct LastFooter(Option<(Rect, f32, Vec<Hint>)>);

fn badge(row: &mut ChildBuilder, button: FcgGamepadButton, art: &Art, size: f32) {
    use FcgGamepadButton as B;
    let fill = match button {
        B::South => Color::srgb(0.51, 0.91, 0.43),
        B::East => Color::srgb(1., 0.45, 0.38),
        B::West => Color::srgb(0.35, 0.75, 1.),
        B::North => Color::srgb(1., 0.81, 0.25),
        _ => Color::srgb(0.8, 0.87, 0.91),
    };
    let label = button.label();
    row.spawn((
        Node {
            min_width: Val::Px(size),
            height: Val::Px(size),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            padding: UiRect::horizontal(Val::Px(if label.len() > 1 { 5. } else { 0. })),
            ..default()
        },
        BackgroundColor(fill),
        FocusPolicy::Pass,
        BorderRadius::all(Val::Px(if label.len() > 1 { 5. } else { size })),
    ))
    .with_children(|b| {
        text(
            b,
            &art.body,
            label,
            size * if label.len() > 1 { 0.48 } else { 0.68 },
            Color::srgb(0.02, 0.06, 0.09),
        )
    });
}

pub(super) fn prompts(
    mut commands: Commands,
    existing: Query<Entity, With<Footer>>,
    tree: navigation::UiTree,
    art: Res<Art>,
    app: Res<GameAppState>,
    mut last: Local<LastFooter>,
) {
    let height = footer_height(&app);
    let next = if height > 0. {
        let controls = tree.controls(&app);
        let current = controls
            .iter()
            .find(|c| Some(&c.key) == app.nav.key.as_ref());
        Some((
            app.safe_bounds(),
            height,
            hints(&app, current.map(|c| &c.action)),
        ))
    } else {
        None
    };
    if last.0 == next {
        return;
    }
    for entity in &existing {
        commands.entity(entity).despawn_recursive();
    }
    last.0 = next;
    let Some((rect, _, items)) = &last.0 else {
        return;
    };
    let small = rect.width() < 1040. || height < 40.;
    let lines = if height > 60. { 2 } else { 1 };
    let size = if small { 19. } else { 25. };
    let font = if small { 12. } else { 16. };
    let gap = if small { 9. } else { 18. };
    let mut groups = vec![Vec::new()];
    let mut width = 0.;
    for &(btn, label) in items {
        let label = if small {
            match label {
                "Prev page" => "Prev",
                "Next page" => "Next",
                "Save copy" => "Save",
                "Collection" => "Browse",
                "Next zone" => "Zone",
                _ => label,
            }
        } else {
            label
        };
        let span = size
            + (btn.label().len().saturating_sub(1) as f32 * size * 0.4)
            + 7.
            + font * 0.59 * label.len() as f32;
        if width + span > rect.width() - 16. {
            if groups.len() == lines {
                break;
            }
            width = 0.;
            groups.push(Vec::new());
        }
        groups.last_mut().unwrap().push((btn, label));
        width += gap + span;
    }
    commands
        .spawn((
            Footer,
            GlobalZIndex(120),
            FocusPolicy::Pass,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(rect.min.x),
                top: Val::Px(rect.max.y - height + 4.),
                width: Val::Px(rect.width()),
                height: Val::Px(height - 4.),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceEvenly,
                align_items: AlignItems::Center,
                border: UiRect::top(Val::Px(1.)),
                ..default()
            },
            BorderColor(GOLD.with_alpha(0.48)),
            BackgroundColor(NIGHT.with_alpha(0.92)),
        ))
        .with_children(|footer| {
            for group in groups {
                footer
                    .spawn((
                        Node {
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(gap),
                            ..default()
                        },
                        FocusPolicy::Pass,
                    ))
                    .with_children(|row| {
                        for (btn, label) in group {
                            row.spawn((
                                Node {
                                    align_items: AlignItems::Center,
                                    column_gap: Val::Px(6.),
                                    ..default()
                                },
                                FocusPolicy::Pass,
                            ))
                            .with_children(|item| {
                                badge(item, btn, &art, size);
                                text(item, &art.body, label, font, PEARL);
                            });
                        }
                    });
            }
        });
}

pub(super) fn dashboard_enabled(app: &GameAppState) -> bool {
    let size = app.ui_bounds().size();
    app.controller_mode() && !app.show_settings && size.x >= 850. && size.y >= 462.
}

fn tile(node: Node, action: UiAction, tint: Color) -> impl Bundle {
    (
        node,
        Button,
        action,
        theater::ButtonSpring::new(tint),
        BorderColor(GOLD.with_alpha(0.67)),
        BorderRadius::all(Val::Px(9.)),
        BackgroundColor(tint),
    )
}

fn tile_box(width: f32, height: f32) -> Node {
    Node {
        width: Val::Percent(width),
        height: Val::Px(height),
        flex_shrink: 0.,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        border: UiRect::all(Val::Px(1.5)),
        ..default()
    }
}

fn row(parent: &mut ChildBuilder, f: impl FnOnce(&mut ChildBuilder)) {
    parent
        .spawn(Node {
            width: Val::Percent(100.),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            flex_shrink: 0.,
            ..default()
        })
        .with_children(f);
}

pub(super) fn dashboard(
    root: &mut ChildBuilder,
    app: &mut GameAppState,
    art: &Art,
    server: &AssetServer,
    images: &Assets<Image>,
) {
    let rect = app.ui_bounds();
    let width = (rect.width() * 0.93).min(1240.);
    let u = (width / 1030.).min(rect.height() / 580.).clamp(0.76, 1.18);
    let hero = 178. * u;
    let mut cards = Vec::new();
    for id in &app.profile.active_deck {
        if !cards.contains(id)
            && app
                .db
                .get(id)
                .is_some_and(|def| def.card_type != CardType::Land)
        {
            cards.push(id.clone());
        }
        if cards.len() == 3 {
            break;
        }
    }
    let fan: Vec<_> = cards
        .iter()
        .map(|id| try_load_card_art(app, server, images, id).unwrap_or_else(|| art.back.clone()))
        .collect();
    let packs = format!("Packs   ·   {}", app.profile.total_pending_boosters());
    let progress = &app.profile.progress;
    let profile = format!(
        "Level {}     /     {} of {} XP",
        progress.level,
        progress.xp_in_level,
        xp_for_level(progress.level)
    );
    root.spawn(Node {
        width: Val::Px(width),
        min_height: Val::Percent(100.),
        flex_direction: FlexDirection::Column,
        align_self: AlignSelf::Center,
        justify_content: JustifyContent::Center,
        row_gap: Val::Px(15. * u),
        flex_shrink: 0.,
        ..default()
    })
    .with_children(|col| {
        row(col, |r| {
            text(r, &art.serif, "Fantasy Card Game", 45. * u, PEARL);
            text(r, &art.body, profile, 19. * u, MINT);
        });
        row(col, |r| {
            for (play, action, title, kicker, info, tint) in [
                (
                    true,
                    UiAction::OpenCampaign,
                    "Campaign",
                    "P L A Y",
                    "Choose a chapter and battle".to_owned(),
                    Color::srgba(0.035, 0.34, 0.32, 0.92),
                ),
                (
                    false,
                    UiAction::OpenCollection,
                    "Decks",
                    "C O L L E C T I O N",
                    format!("{} / 40 cards in deck", app.profile.active_deck.len()),
                    Color::srgba(0.14, 0.19, 0.31, 0.95),
                ),
            ] {
                let mut node = tile_box(49., hero);
                node.flex_direction = FlexDirection::Column;
                node.align_items = AlignItems::FlexStart;
                node.padding = UiRect::horizontal(Val::Px(23. * u));
                node.row_gap = Val::Px(6. * u);
                r.spawn(tile(node, action, tint)).with_children(|b| {
                    text(b, &art.body, kicker, 14. * u, GOLD);
                    text(b, &art.serif, title, 39. * u, PEARL);
                    text(b, &art.body, info, 17. * u, MINT);
                    let faces = if play {
                        std::slice::from_ref(&art.back)
                    } else {
                        &fan[..]
                    };
                    for (i, face) in faces.iter().enumerate() {
                        let side = i as f32 - (faces.len() as f32 - 1.) / 2.;
                        let w = 82. * u;
                        b.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                width: Val::Px(w),
                                height: Val::Px(w * 1.4),
                                right: Val::Px((58. - side * 31.) * u),
                                top: Val::Px((26. + side.abs() * 9.) * u),
                                ..default()
                            },
                            ImageNode::new(face.clone()),
                            FocusPolicy::Pass,
                            Transform::from_rotation(Quat::from_rotation_z(if play {
                                0.16
                            } else {
                                side * 0.20
                            })),
                            ZIndex(if side == 0. { 2 } else { 1 }),
                        ));
                    }
                });
            }
        });
        text(col, &art.body, "Q U I C K    D U E L", 14. * u, GOLD);
        row(col, |r| {
            for (difficulty, title) in [
                (Difficulty::Easy, "Easy"),
                (Difficulty::Normal, "Normal"),
                (Difficulty::Hard, "Hard"),
            ] {
                r.spawn(tile(
                    tile_box(32., 63. * u),
                    UiAction::StartMatch(difficulty),
                    Color::srgb(0.075, 0.18, 0.24),
                ))
                .with_children(|b| text(b, &art.serif, title, 24. * u, PEARL));
            }
        });
        row(col, |r| {
            for (title, action) in [
                ("LAN & Trade", UiAction::OpenLanLobby),
                (packs.as_str(), UiAction::OpenBoosters),
                ("Quests", UiAction::OpenQuests),
                ("How to play", UiAction::OpenTutorial),
            ] {
                r.spawn(tile(
                    tile_box(23.5, 57. * u),
                    action,
                    Color::srgb(0.065, 0.12, 0.20),
                ))
                .with_children(|b| text(b, &art.body, title, 19. * u, PEARL));
            }
        });
        row(col, |r| {
            text(
                r,
                &art.body,
                format!(
                    "MELODIUM HOUSE    /    v{}",
                    app.lan.local_version.game_semver
                ),
                14. * u,
                GOLD,
            );
            for (title, action) in [
                ("Settings", UiAction::ToggleSettings),
                ("Credits", UiAction::OpenCredits),
                ("Quit", UiAction::QuitApp),
            ] {
                r.spawn(tile(tile_box(16., 42. * u), action, NIGHT))
                    .with_children(|b| text(b, &art.body, title, 16. * u, PEARL));
            }
        });
        if let Some(error) = &app.save_error {
            text(col, &art.body, error, 15. * u, Color::srgb(1., 0.63, 0.45));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_and_match_prompts_use_the_saved_assignments() {
        use FcgGamepadButton as B;
        let mut app = GameAppState::new(DeviceFormFactor::DesktopWindow, 1280, 800);
        app.tutorial_open = false;
        app.input_router
            .bindings
            .rebind(B::North, SemanticUiAction::PassPriority);
        let home = hints(&app, None);
        assert!(home.contains(&(B::North, "Decks")));
        assert!(!home.contains(&(B::West, "Decks")));
        app.screen = AppScreen::Match;
        let card = UiAction::InspectCard("0001".into());
        let duel = hints(&app, Some(&card));
        assert!(duel.contains(&(B::North, "Pass")));
        assert!(duel.contains(&(B::West, "Inspect")));
        assert!(duel.contains(&(B::LeftStickPress, "Moves")));
        app.nav.inspecting = true;
        assert_eq!(hints(&app, Some(&card)), [(B::East, "Close")]);
    }
}
