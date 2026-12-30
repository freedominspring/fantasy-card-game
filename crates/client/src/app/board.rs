//! The duel table is one projected view for local play, host and guest. Motion
//! is keyed by card slot or permanent ID and survives UI tree reconstruction.
use super::theater::{Art, ShadowStyle};
use super::*;
use bevy::ui::{FocusPolicy, UiSystem};
use fcg_core::state::{Permanent, Phase};
use fcg_net::PlayerView;

const GOLD: Color = Color::srgb(0.97, 0.80, 0.48);
const PALE: Color = Color::srgb(1., 0.95, 0.83);
const SEA: Color = Color::srgb(0.42, 0.97, 0.87);
const FIRE: Color = Color::srgb(1., 0.50, 0.33);
const INK: Color = Color::srgba(0.045, 0.061, 0.117, 0.95);
const TRIM: Color = Color::srgba(0.82, 0.64, 0.37, 0.55);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Anchor {
    Life(PlayerId),
    Deck(PlayerId),
    EnemyHand,
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Drag>()
        .add_systems(Update, drag_hand.before(handle_keyboard_and_gamepad_input))
        .add_systems(
            PostUpdate,
            (animate_cards, animate_controls).before(UiSystem::Layout),
        );
}

#[derive(Resource, Default)]
pub(super) struct Drag(Option<Held>);

struct Held {
    index: usize,
    card: String,
    origin: Vec2,
    offset: Vec2,
    finger: Option<u64>,
    since: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Release {
    Inspect,
    Play,
    Return,
}

fn release(offset: Vec2, seconds: f32) -> Release {
    // A stationary long press inspects. An upward throw commits, a sideways or
    // downward pull returns the card without changing the authoritative game.
    if offset.y < -36. {
        Release::Play
    } else if offset.length() > 12. {
        Release::Return
    } else if seconds >= 0.45 {
        Release::Inspect
    } else {
        Release::Play
    }
}

fn local_hand(app: &GameAppState) -> Option<&[String]> {
    if app.match_mode == MatchMode::LanGuest {
        Some(&app.lan.guest_view.as_ref()?.my_hand)
    } else {
        Some(&app.match_state.as_ref()?.player(app.local_actor()).hand)
    }
}

fn drag_hand(
    mut drag: ResMut<Drag>,
    mut app: ResMut<GameAppState>,
    hands: Query<(&UiAction, &Interaction), Changed<Interaction>>,
    windows: Query<&Window>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
) {
    let Some(window) = windows.iter().find(|w| w.focused) else {
        drag.0 = None;
        return;
    };
    if app.screen != AppScreen::Match
        || app.match_menu.is_some()
        || app.picker.is_some()
        || app.tutorial_open
        || app.nav.inspecting
    {
        drag.0 = None;
        return;
    }
    if drag.0.is_none() {
        let Some(index) = hands.iter().find_map(|(action, interaction)| match action {
            UiAction::PlayHandCard(i) if *interaction == Interaction::Pressed => Some(*i),
            _ => None,
        }) else {
            return;
        };
        let Some(card) = local_hand(&app).and_then(|h| h.get(index)).cloned() else {
            return;
        };
        app.nav.visible = false;
        let touch = touches
            .iter_just_pressed()
            .next()
            .or_else(|| touches.iter().next());
        let Some(origin) = touch
            .map(|t| t.position())
            .or_else(|| window.cursor_position())
        else {
            return;
        };
        app.input_router.mode = if touch.is_some() {
            InputMode::Touch
        } else {
            InputMode::MouseKeyboard
        };
        drag.0 = Some(Held {
            index,
            card,
            origin,
            offset: Vec2::ZERO,
            finger: touch.map(|t| t.id()),
            since: Instant::now(),
        });
    }
    let Some(held) = &mut drag.0 else { return };
    let (position, released) = if let Some(finger) = held.finger {
        (
            touches
                .get_pressed(finger)
                .or_else(|| touches.get_released(finger))
                .map(|t| t.position()),
            touches.just_released(finger),
        )
    } else {
        (
            window.cursor_position(),
            mouse.just_released(MouseButton::Left),
        )
    };
    let Some(pos) = position else {
        drag.0 = None;
        return;
    };
    held.offset = pos - held.origin;
    // Capturing a hand card and scrolling the board are mutually exclusive.
    if held.finger.is_some() {
        app.nav.touch = None;
    }
    if released {
        if local_hand(&app).and_then(|h| h.get(held.index)) == Some(&held.card) {
            match release(held.offset, held.since.elapsed().as_secs_f32()) {
                Release::Play => app.nav.pending.push(UiAction::PlayHandCard(held.index)),
                Release::Inspect => app
                    .nav
                    .pending
                    .push(UiAction::InspectCard(held.card.clone())),
                Release::Return => {}
            }
        }
        drag.0 = None;
    } else if held.finger.is_none() && !mouse.pressed(MouseButton::Left) {
        drag.0 = None;
    }
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
enum Piece {
    Hand(usize, String),
    Back(usize),
    Field(u64),
}

#[derive(Component)]
struct Pose {
    piece: Piece,
    hand_focus: Option<HandFocus>,
    at: Vec2,
    angle: f32,
    order: i32,
    glow: Option<Color>,
}

#[derive(Default)]
struct Motion {
    cards: HashMap<Piece, Frame>,
    started: Option<Instant>,
    age: f32,
}

struct Frame {
    at: Vec2,
    angle: f32,
    lift: f32,
    seen: bool,
}

#[allow(clippy::type_complexity)]
fn animate_cards(
    time: Res<Time>,
    app: Res<GameAppState>,
    drag: Res<Drag>,
    mut motion: Local<Motion>,
    mut cards: Query<(
        &Pose,
        &mut Node,
        &mut Transform,
        &mut ZIndex,
        &mut ShadowStyle,
        Option<&Interaction>,
        Has<navigation::FocusHighlight>,
    )>,
) {
    if app.screen != AppScreen::Match || motion.started != app.match_started_at {
        *motion = Motion {
            started: app.match_started_at,
            ..default()
        };
        if app.screen != AppScreen::Match {
            return;
        }
    }
    let dt = time.delta_secs().min(0.1);
    motion.age += dt;
    let age = motion.age;
    let blend = if app.reduced_motion {
        1.
    } else {
        1. - (-17. * dt).exp()
    };
    for frame in motion.cards.values_mut() {
        frame.seen = false
    }
    for (pose, mut node, mut transform, mut z, mut shadow, interaction, focus) in &mut cards {
        let frame = motion.cards.entry(pose.piece.clone()).or_insert(Frame {
            at: pose.at,
            angle: pose.angle,
            lift: 0.,
            seen: true,
        });
        frame.seen = true;
        let held = drag
            .0
            .as_ref()
            .filter(|h| matches!(&pose.piece, Piece::Hand(i,_) if *i==h.index));
        let pointer_over =
            !app.controller_mode() && interaction.is_some_and(|v| *v != Interaction::None);
        let hot = (focus || pointer_over) && app.picker.is_none() && app.match_menu.is_none();
        let hover = if hot || held.is_some() { 1. } else { 0. };
        frame.lift += (hover - frame.lift) * blend;
        frame.angle += (pose.angle * (1. - frame.lift) - frame.angle) * blend;
        frame.at = frame.at.lerp(pose.at, blend);
        let mut angle = frame.angle;
        let mut at = frame.at;
        let hand = matches!(pose.piece, Piece::Hand(..));
        let mut scale = 1. + frame.lift * 0.1;
        if let Some(held) = held {
            at = pose.at + held.offset;
            frame.at = at;
            angle = 0.;
            scale = 1. + frame.lift * 0.19;
        } else {
            if let Some(zoom) = pose.hand_focus {
                at += zoom.offset * frame.lift;
                scale = 1. + (zoom.scale - 1.) * frame.lift;
            }
            // Launch the opening deal from each player's own draw pile. New
            // draws later in a match have separate event-based choreography.
            if let Piece::Back(i) | Piece::Hand(i, _) = pose.piece {
                if !app.reduced_motion && !hot {
                    let t = ((age - 0.055 * (i.min(9) as f32)) / 0.46).clamp(0., 1.);
                    let remain = (1. - t).powi(3);
                    at.x += (app.viewport.0 - 90. - at.x) * remain;
                    at.y += if hand { -75. } else { 12. } * remain;
                    angle += remain * 0.8;
                    scale *= 0.3 + 0.7 * (1. - remain);
                }
            }
        }
        if let Some(color) = pose.glow {
            let pulse = if app.reduced_motion {
                0.
            } else {
                (3.4 * age + pose.order as f32 * 0.2).sin()
            };
            shadow.0.color = color.with_alpha(0.48 + 0.15 * pulse);
            shadow.0.blur_radius = Val::Px(12. + 3. * pulse + 6. * frame.lift);
        }
        node.left = Val::Px(at.x);
        node.top = Val::Px(at.y);
        transform.rotation = Quat::from_rotation_z(angle);
        transform.scale = Vec3::new(scale, scale, 1.);
        z.0 = if held.is_some() {
            40
        } else if hot {
            30
        } else {
            pose.order
        };
    }
    motion.cards.retain(|_, f| f.seen);
}

fn slot(x: f32, y: f32, w: f32, h: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: Val::Px(w),
        height: Val::Px(h),
        left: Val::Px(x),
        top: Val::Px(y),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    }
}

fn outline(mut node: Node, bg: Color, edge: Color, r: f32) -> impl Bundle {
    node.border = UiRect::all(Val::Px(1.));
    (
        node,
        BackgroundColor(bg),
        BorderColor(edge),
        BorderRadius::all(Val::Px(r)),
    )
}

fn caption(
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
        TextLayout::new_with_justify(JustifyText::Center),
        FocusPolicy::Pass,
    ));
}

fn shadow() -> ShadowStyle {
    ShadowStyle(BoxShadow {
        color: Color::srgba(0., 0., 0., 0.6),
        x_offset: Val::ZERO,
        y_offset: Val::Px(3.),
        spread_radius: Val::Px(1.),
        blur_radius: Val::Px(8.),
    })
}

fn picture(b: &mut ChildBuilder, h: &Handle<Image>, w: f32, tall: f32, tint: Color) {
    b.spawn((
        slot(0., 0., w, tall),
        ImageNode {
            image: h.clone(),
            color: tint,
            ..default()
        },
        FocusPolicy::Pass,
    ));
}

#[derive(Component)]
pub(super) struct Command {
    on: bool,
    tint: Color,
}

fn animate_controls(
    mut buttons: Query<(
        &Command,
        Has<navigation::FocusHighlight>,
        &Interaction,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
) {
    for (button, focused, state, mut bg, mut edge) in &mut buttons {
        let active = focused || *state != Interaction::None;
        bg.0 = match state {
            Interaction::Pressed => Color::srgb(0.45, 0.29, 0.10),
            Interaction::Hovered => Color::srgb(0.20, 0.28, 0.36),
            Interaction::None if focused => button.tint.mix(&SEA, 0.22),
            Interaction::None => button.tint,
        };
        edge.0 = if active || button.on { GOLD } else { TRIM };
    }
}

// Commands are a fixed sibling of the scrollable board. Both the scroll
// viewport and the actual buttons use the same row measurements.
#[derive(Debug)]
struct CommandBar {
    width: f32,
    button_height: f32,
    compact: bool,
    handheld: bool,
}

impl CommandBar {
    const GAP: f32 = 5.;

    fn new(size: Vec2, handheld: bool) -> Self {
        let compact = size.x < 540.;
        let button_height = if handheld {
            48.
        } else if compact {
            36.
        } else if size.y < 485. {
            34.
        } else {
            41.
        };
        Self {
            width: size.x,
            button_height,
            compact,
            handheld,
        }
    }

    fn height(&self) -> f32 {
        if self.compact {
            self.button_height * 2. + Self::GAP
        } else {
            self.button_height
        }
    }

    fn rect(&self, position: usize) -> Rect {
        let (row, col, count) = if !self.compact {
            (0, position, 7)
        } else if position < 4 {
            (0, position, 4)
        } else {
            (1, position - 4, 3)
        };
        let span = self.width.min(1020.);
        let width = (span - Self::GAP * (count - 1) as f32) / count as f32;
        let x = (self.width - span) * 0.5 + (Self::GAP + width) * col as f32;
        let y = (self.button_height + Self::GAP) * row as f32;
        Rect::new(x, y, x + width, y + self.button_height)
    }
}

fn controls(
    root: &mut ChildBuilder,
    app: &GameAppState,
    view: &PlayerView,
    art: &Art,
    bar: &CommandBar,
) {
    let w = bar.width;
    let compact = bar.compact;
    let my_turn = view.priority_player == view.viewer && !view.legal_actions.is_empty();
    let pass = if !my_turn {
        "Waiting"
    } else if view.phase == Phase::CloseDiscard {
        "Discard"
    } else if w < 805. {
        "Pass"
    } else {
        "Pass priority"
    };
    let labels = [
        ("Menu", UiAction::BackToMenu, false),
        ("Concede", UiAction::Concede, false),
        (
            if app.auto_pass { "Auto on" } else { "Auto off" },
            UiAction::ToggleAutoPass,
            app.auto_pass,
        ),
        (
            if compact { "Moves" } else { "All moves" },
            UiAction::AllLegalMoves,
            false,
        ),
        (
            "Attack all",
            UiAction::AttackAll,
            my_turn && view.phase == Phase::BattleDeclareAttackers,
        ),
        (
            "No blocks",
            UiAction::NoBlocks,
            my_turn
                && view.phase == Phase::BattleDeclareBlockers
                && view.active_player != view.viewer
                && view.combat.blockers.is_empty()
                && view.stack.is_empty(),
        ),
        (pass, UiAction::PassPriority, my_turn),
    ];
    // Keep Pass in the centre on phones. Put Concede away from it,
    // and use the same visual order for directional focus navigation.
    let order = match (bar.handheld, compact) {
        (true, true) => [0, 2, 3, 1, 4, 6, 5],
        (true, false) => [0, 1, 4, 6, 5, 3, 2],
        _ => [0, 1, 2, 3, 4, 5, 6],
    };
    for (position, i) in order.into_iter().enumerate() {
        let (name, action, on) = labels[i].clone();
        let bounds = bar.rect(position);
        let tint = match (i, on) {
            (6, true) => Color::srgb(0.08, 0.39, 0.37),
            (4 | 5, true) => Color::srgb(0.50, 0.18, 0.11),
            (2, true) => Color::srgb(0.12, 0.25, 0.26),
            _ => INK,
        };
        root.spawn((
            Button,
            action,
            Command { on, tint },
            outline(
                slot(bounds.min.x, bounds.min.y, bounds.width(), bounds.height()),
                tint,
                if on { GOLD } else { TRIM },
                7.,
            ),
            shadow(),
        ))
        .with_children(|b| {
            caption(
                b,
                &art.body,
                name,
                if w < 805. { 13. } else { 16. },
                if on {
                    PALE
                } else if i == 1 {
                    Color::srgb(1., 0.73, 0.64)
                } else {
                    Color::srgb(0.87, 0.87, 0.92)
                },
            )
        });
    }
}

fn crest(b: &mut ChildBuilder, art: &Art, view: &PlayerView, player: PlayerId, y: f32, l: &Layout) {
    let w = l.w;
    let own = player == view.viewer;
    let (life, deck, discarded, tone) = if own {
        (view.my_life, view.my_deck_count, view.my_discard.len(), SEA)
    } else {
        (
            view.opp_life,
            view.opp_deck_count,
            view.opp_discard.len(),
            FIRE,
        )
    };
    let small = l.short || w < 650.;
    let side = if small { 42. } else { 52. };
    let width = if small { 107. } else { 176. };
    let bg = if own {
        Color::srgb(0.05, 0.25, 0.25)
    } else {
        Color::srgb(0.32, 0.12, 0.16)
    };
    b.spawn((
        outline(slot(1., y + 4., width, side - 8.), INK, TRIM, 20.),
        FocusPolicy::Pass,
    ));
    b.spawn((
        Anchor::Life(player),
        outline(slot(0., y, side, side), bg, GOLD, side),
        shadow(),
    ))
    .with_children(|badge| {
        caption(badge, &art.serif, life.to_string(), side * 0.51, PALE);
    });
    let label = if own {
        "YOU"
    } else if small {
        "RIVAL"
    } else {
        "OPPONENT"
    };
    let desc = if own {
        format!("{} essence", view.my_essence.total(false))
    } else {
        format!("{} in hand", view.opp_hand_count)
    };
    b.spawn(Node {
        flex_direction: FlexDirection::Column,
        ..slot(side, y, width - side - 3., side)
    })
    .with_children(|info| {
        caption(info, &art.body, label, if small { 11. } else { 14. }, tone);
        caption(info, &art.body, desc, if small { 10. } else { 12. }, PALE);
    });
    let deck_w = if small { 78. } else { 126. };
    b.spawn(outline(
        slot(w - deck_w, y + 4., deck_w - 8., side - 8.),
        INK,
        TRIM,
        10.,
    ))
    .with_children(|d| {
        d.spawn(Node {
            flex_direction: FlexDirection::Column,
            ..slot(0., 0., deck_w - side * 0.7 - 4., side - 10.)
        })
        .with_children(|c| {
            caption(
                c,
                &art.body,
                format!("Deck {deck}"),
                if small { 11. } else { 14. },
                PALE,
            );
            if !small {
                caption(c, &art.body, format!("Discard {discarded}"), 12., GOLD);
            }
        });
    });
    let stack_w = side / 1.4;
    b.spawn((
        Anchor::Deck(player),
        slot(w - stack_w - 4., y, stack_w, side),
    ))
    .with_children(|d| {
        for k in 0..deck.min(3) {
            d.spawn((
                slot(k as f32 * 1.7, -(k as f32), stack_w, side),
                ImageNode::new(art.back.clone()),
            ));
        }
    });
}

fn fan_step(width: f32, card: f32, count: usize) -> f32 {
    if count <= 1 {
        0.
    } else {
        ((width - card) / (count - 1) as f32).clamp(0., card * 0.92)
    }
}

fn fan_offset(i: usize, count: usize) -> f32 {
    if count <= 1 {
        0.
    } else {
        i as f32 * 2. / (count - 1) as f32 - 1.
    }
}

fn enemy_hand(b: &mut ChildBuilder, art: &Art, count: usize, l: &Layout) {
    let w = l.w;
    let small = l.short || w < 650.;
    let max_span = (w - if small { 218. } else { 384. }).clamp(44., 330.);
    let count = count.min(14);
    let cw = if l.short {
        20.
    } else if small {
        30.
    } else {
        43.
    };
    let step = fan_step(max_span, cw, count).min(cw * 0.72);
    let center = w * 0.5;
    b.spawn((Anchor::EnemyHand, slot(center - 1., 22., 2., 2.)));
    for i in 0..count {
        let v = fan_offset(i, count);
        let at = Vec2::new(
            center - cw * 0.5 + step * (i as f32 - (count - 1) as f32 * 0.5),
            8. - v * v * 7.,
        );
        b.spawn((
            slot(at.x, at.y, cw, cw * 1.4),
            ImageNode::new(art.back.clone()),
            Pose {
                piece: Piece::Back(i),
                hand_focus: None,
                at,
                angle: -v * 0.16,
                order: i as i32,
                glow: None,
            },
            ZIndex(i as i32),
            shadow(),
        ));
    }
}

#[derive(Debug)]
struct Layout {
    w: f32,
    h: f32,
    compact: bool,
    short: bool,
    field_top: f32,
    lane: f32,
    phase_y: f32,
    local_field: f32,
    local_bar: f32,
    hand_top: f32,
    hand_height: f32,
    hand_span: f32,
    field_capacity: usize,
    hand_capacity: usize,
}

#[derive(Clone, Copy)]
struct HandFocus {
    offset: Vec2,
    scale: f32,
}

impl Layout {
    fn status_rect(&self) -> Rect {
        let (y, width, height) = if self.short {
            (self.field_top - 14., self.w - 352., 15.)
        } else if self.w < 675. {
            (self.local_bar + 51., self.w - 4., 34.)
        } else {
            (self.local_bar + 8., self.w - 382., 34.)
        };
        Rect::from_center_size(
            Vec2::new(self.w * 0.5, y + height * 0.5),
            Vec2::new(width, height),
        )
    }

    fn hand_width(&self, count: usize) -> f32 {
        ((self.hand_height - 20.) / 1.4)
            .min(self.hand_span - count.saturating_sub(1) as f32 * 34.)
            .max(if self.short { 27. } else { 44. })
    }

    // Bevy scales from the card centre. Keep the raised card and its
    // outline clear of the status text, the field and adjacent hand rows.
    fn hand_focus(&self, row: usize, at: Vec2, size: Vec2) -> HandFocus {
        let top = self.hand_top + row as f32 * self.hand_height;
        let ceiling = if row == 0 && !self.short {
            self.status_rect().max.y
        } else {
            top
        };
        let area = Rect::new(
            (self.w - self.hand_span) * 0.5,
            ceiling,
            (self.w + self.hand_span) * 0.5,
            top + self.hand_height,
        );
        let room = area.size() - Vec2::splat(12.);
        let scale = (room / size).min_element().min(1.19);
        let slack = ((room - size * scale) * 0.5).max(Vec2::ZERO);
        let center = at + size * 0.5;
        let target = (center - Vec2::Y * 12.).clamp(area.center() - slack, area.center() + slack);
        HandFocus {
            offset: target - center,
            scale,
        }
    }

    fn new(w: f32, h: f32, enemy: usize, friendly: usize, hand: usize) -> Self {
        let w = w.floor().max(250.);
        let short = h < 445. && w >= 540.;
        let compact = w < 540.;
        let field_top = if short { 48. } else { 76. };
        let rail = if compact {
            64.
        } else if short {
            30.
        } else {
            48.
        };
        let bar = if short {
            0.
        } else if w < 675. {
            93.
        } else {
            62.
        };
        let spare = h - field_top - rail - bar;
        let hand_height = if short {
            (spare * 0.41).max(58.)
        } else {
            (spare * 0.38).clamp(116., 265.)
        };
        let lane = ((spare - hand_height) * 0.5)
            .floor()
            .max(if short { 35. } else { 82. });
        let field_capacity = ((w - 12.) / 55.).floor().max(1.) as usize;
        let hand_span = if short { w - 251. } else { w - 16. };
        let hand_capacity = (((hand_span - 65.) / 36.).floor() as usize + 1).max(1);
        let phase_y = field_top + lane * enemy.max(1).div_ceil(field_capacity) as f32;
        let local_field = phase_y + rail;
        let local_bar = local_field + lane * friendly.max(1).div_ceil(field_capacity) as f32;
        let hand_top = local_bar + bar;
        let height = hand_top + hand_height * hand.max(1).div_ceil(hand_capacity) as f32;
        Self {
            w,
            h: height,
            short,
            compact,
            field_top,
            lane,
            phase_y,
            local_field,
            local_bar,
            hand_top,
            hand_height,
            hand_span,
            field_capacity,
            hand_capacity,
        }
    }
}

fn priority_prompt(view: &PlayerView, auto_pass: bool) -> &'static str {
    if view.viewer != view.priority_player {
        "Rival priority"
    } else if view.legal_actions.is_empty() {
        "Waiting"
    } else if view.phase == Phase::CloseDiscard {
        "Choose discard"
    } else if view.can_auto_pass() {
        if auto_pass {
            "Auto-passing"
        } else {
            "Pass to continue"
        }
    } else if view
        .legal_actions
        .iter()
        .any(|a| matches!(a, Action::DeclareBlockers { .. }))
    {
        "Block or pass"
    } else if !view.stack.is_empty() || view.phase == Phase::BattleDeclareBlockers {
        "Reply or pass"
    } else {
        "Your priority"
    }
}

fn phases(b: &mut ChildBuilder, art: &Art, view: &PlayerView, l: &Layout, auto_pass: bool) {
    let mine = view.viewer == view.priority_player;
    let turn = if view.active_player == view.viewer {
        "Your turn"
    } else {
        "Rival's turn"
    };
    let priority = priority_prompt(view, auto_pass);
    let stack = if view.stack.is_empty() {
        String::new()
    } else {
        format!(" · {}", view.stack.len())
    };
    let tone = if mine { SEA } else { FIRE };
    let w = l.w;
    let bar = l.local_field - l.phase_y;
    let center = w * 0.5;
    let compact = w < 830.;
    let chip_h = if l.short { 24. } else { 30. };
    let chip_w = if l.compact {
        ((w - 8.) / 5.).min(80.)
    } else {
        ((w - 276.) / 5.).clamp(49., 94.)
    };
    let mid = l.phase_y + if l.compact { 18. } else { bar * 0.5 };
    b.spawn((slot(0., mid - 0.5, w, 1.), BackgroundColor(TRIM)));
    let stages = [
        (Phase::FirstBuild, "Build"),
        (Phase::BattleDeclareAttackers, "Attack"),
        (Phase::BattleDeclareBlockers, "Block"),
        (Phase::SecondBuild, "Build II"),
        (Phase::CloseDiscard, "Close"),
    ];
    for (i, (phase, name)) in stages.into_iter().enumerate() {
        let current = view.phase == phase;
        let x = center + (i as f32 - 2.5) * chip_w;
        b.spawn(outline(
            slot(x + 1., mid - chip_h / 2., chip_w - 2., chip_h),
            if current {
                Color::srgb(0.48, 0.30, 0.11)
            } else {
                INK
            },
            if current { GOLD } else { TRIM },
            4.,
        ))
        .with_children(|tab| {
            caption(
                tab,
                &art.body,
                name,
                if compact { 12. } else { 14. },
                if current {
                    PALE
                } else {
                    Color::srgb(0.72, 0.78, 0.84)
                },
            )
        });
    }
    let round = format!("R{}   {:?}   /   {turn}", view.round, view.time_of_day);
    let width = if l.compact {
        w * 0.5 - 2.
    } else {
        (center - 2.5 * chip_w - 8.).min(220.)
    };
    let y = if l.compact {
        mid + 19.
    } else {
        mid - chip_h * 0.5
    };
    for (x, value, tint) in [
        (0., round, PALE),
        (w - width, format!("{priority}{stack}"), tone),
    ] {
        b.spawn(outline(
            slot(x, y, width, if l.compact { 23. } else { chip_h }),
            INK,
            TRIM,
            12.,
        ))
        .with_children(|p| caption(p, &art.body, value, if compact { 11. } else { 14. }, tint));
    }
}

fn playable(view: &PlayerView, index: usize) -> bool {
    view.legal_actions.iter().any(|action| match action {
        Action::PlayLand { hand_index }
        | Action::PlaySoldier { hand_index, .. }
        | Action::PlayRelic { hand_index, .. }
        | Action::CastSpell { hand_index, .. } => view
            .my_hand
            .get(*hand_index)
            .is_some_and(|id| view.my_hand.get(index) == Some(id)),
        Action::DiscardCard { hand_index } => *hand_index == index,
        _ => false,
    })
}

struct Table<'a> {
    app: &'a GameAppState,
    art: &'a Art,
    view: &'a PlayerView,
    layout: &'a Layout,
    faces: HashMap<String, Handle<Image>>,
}

impl Table<'_> {
    fn hand(&self, b: &mut ChildBuilder) {
        let l = self.layout;
        if self.view.my_hand.is_empty() {
            b.spawn(slot(0., l.hand_top, l.w, l.hand_height))
                .with_children(|p| caption(p, &self.art.serif, "Empty hand", 18., GOLD));
        }
        for (row, cards) in self.view.my_hand.chunks(l.hand_capacity).enumerate() {
            let count = cards.len();
            let cw = l.hand_width(count);
            let ch = cw * 1.4;
            let step = fan_step(l.hand_span, cw, count);
            for (i, id) in cards.iter().enumerate() {
                let index = i + row * l.hand_capacity;
                let Some(def) = self.app.db.get(id) else {
                    continue;
                };
                let v = fan_offset(i, count);
                let x = (l.w - cw) * 0.5 + (i as f32 - (count - 1) as f32 * 0.5) * step;
                let y = l.hand_top + row as f32 * l.hand_height + 4. + v * v * 10.;
                let live = playable(self.view, index);
                let edge = if live { SEA } else { TRIM };
                let bg = faction_color(def.factions.first().copied());
                let order = (i as i32).min(24);
                let pose = Pose {
                    piece: Piece::Hand(index, id.clone()),
                    hand_focus: Some(l.hand_focus(row, Vec2::new(x, y), Vec2::new(cw, ch))),
                    at: Vec2::new(x, y),
                    order,
                    angle: v * 0.125,
                    glow: live.then_some(SEA),
                };
                b.spawn((
                    Button,
                    UiAction::PlayHandCard(index),
                    pose,
                    ZIndex(order),
                    outline(slot(x, y, cw, ch), bg, edge, 6.),
                    shadow(),
                ))
                .with_children(|card| {
                    if let Some(face) = self.faces.get(id) {
                        picture(card, face, cw - 2., ch - 2., Color::WHITE);
                        // Keep the illustration unobstructed. On roomy hands the
                        // printed ability box doubles as a readable title band.
                        if cw >= 96. && (count == 1 || step >= cw * 0.8) {
                            card.spawn((
                                slot(2., ch * 0.63, cw - 6., ch * 0.24),
                                BackgroundColor(INK),
                                BorderRadius::all(Val::Px(3.)),
                                FocusPolicy::Pass,
                            ))
                            .with_children(|label| {
                                caption(
                                    label,
                                    &self.art.body,
                                    &def.name,
                                    (cw * 0.105).clamp(11., 15.),
                                    PALE,
                                );
                            });
                        }
                    } else {
                        caption(
                            card,
                            &self.art.body,
                            &def.name,
                            if cw < 80. { 11. } else { 14. },
                            PALE,
                        );
                    }
                    let side = if cw < 70. { 19. } else { 24. };
                    let cost = if def.card_type == CardType::Land {
                        "L".into()
                    } else {
                        def.cost.total(0).to_string()
                    };
                    card.spawn(outline(slot(-2., -2., side, side), INK, edge, side))
                        .with_children(|token| {
                            caption(
                                token,
                                &self.art.body,
                                cost,
                                side * 0.63,
                                if live { SEA } else { PALE },
                            );
                        });
                });
            }
        }
    }

    fn lane(&self, b: &mut ChildBuilder, player: PlayerId) {
        let l = self.layout;
        let own = player == self.view.viewer;
        let y0 = if own { l.local_field } else { l.field_top };
        let list: Vec<_> = self
            .view
            .permanents
            .iter()
            .filter(|p| p.controller == player)
            .collect();
        if list.is_empty() {
            let y = y0 + l.lane * 0.5;
            let w = (l.w * 0.47).min(194.);
            let x = (l.w - w) * 0.5;
            let color = if own { SEA } else { FIRE };
            b.spawn((
                slot(x, y - 14., w, 28.),
                BackgroundColor(INK.with_alpha(0.55)),
                BorderRadius::MAX,
            ))
            .with_children(|plate| {
                caption(
                    plate,
                    &self.art.serif,
                    if own { "Your field" } else { "Rival field" },
                    if l.short { 13. } else { 16. },
                    PALE.with_alpha(0.85),
                );
            });
            for dx in [x + 12., x + w - 12.] {
                b.spawn((
                    slot(dx - 3., y - 3., 6., 6.),
                    Transform::from_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4)),
                    BackgroundColor(color),
                ));
            }
        }
        for (row, pieces) in list.chunks(l.field_capacity).enumerate() {
            let count = pieces.len() as f32;
            let pitch = ((l.w - 12.) / count)
                .min(((l.lane - 8.) / 1.35 + 10.).max(46.))
                .min(148.);
            let width = (pitch - 8.).max(38.);
            let height = (width * 1.4).min(l.lane - 6.);
            for (i, perm) in pieces.iter().enumerate() {
                let x = l.w * 0.5 + (i as f32 - (count - 1.) * 0.5) * pitch - width * 0.5;
                let y = y0 + row as f32 * l.lane + (l.lane - height) * 0.5;
                self.permanent(
                    b,
                    perm,
                    slot(x, y, width, height),
                    Vec2::new(x, y),
                    Vec2::new(width, height),
                );
            }
        }
    }

    fn permanent(&self, b: &mut ChildBuilder, p: &Permanent, node: Node, at: Vec2, size: Vec2) {
        let combat = &self.view.combat;
        let striking = combat.attackers.contains(&p.id);
        let defending = combat.blockers.iter().any(|(blocker, _)| *blocker == p.id);
        let target = is_targeted(self.app, p.id);
        let glow = if target || striking {
            Some(FIRE)
        } else if defending {
            Some(SEA)
        } else {
            None
        };
        let edge = glow.unwrap_or(if p.tapped { TRIM } else { GOLD });
        let pose = Pose {
            piece: Piece::Field(p.id),
            hand_focus: None,
            at,
            angle: if p.tapped { 0.17 } else { 0. },
            order: 1,
            glow,
        };
        b.spawn((
            Button,
            UiAction::PermanentClicked(p.id),
            pose,
            ZIndex(1),
            outline(node, faction_color(p.factions.first().copied()), edge, 5.),
            shadow(),
        ))
        .with_children(|card| {
            if let Some(face) = self.faces.get(&p.card_id) {
                picture(
                    card,
                    face,
                    size.x - 2.,
                    size.y - 2.,
                    if p.tapped {
                        Color::srgb(0.57, 0.61, 0.66)
                    } else {
                        Color::WHITE
                    },
                );
            } else {
                caption(card, &self.art.body, &p.name, 11., PALE);
            }
            let tag = if target {
                "Target".into()
            } else if striking {
                "Attack".into()
            } else if defending {
                "Block".into()
            } else if p.tapped {
                "Tapped".into()
            } else {
                format!("#{}", p.id)
            };
            let width = if target || striking || defending || p.tapped {
                size.x
            } else {
                size.x.min(37.)
            };
            card.spawn(outline(slot(-1., -1., width, 16.), INK, edge, 4.))
                .with_children(|label| {
                    caption(label, &self.art.body, tag, 10., PALE);
                });
            if p.card_type == CardType::Soldier {
                let (atk, hp) = self
                    .app
                    .match_state
                    .as_ref()
                    .filter(|_| self.app.match_mode != MatchMode::LanGuest)
                    .map(|s| s.effective_stats(&self.app.db, p.id))
                    .unwrap_or((p.base_attack + p.temp_attack, p.base_health + p.temp_health));
                let h = if size.x < 65. { 18. } else { 24. };
                card.spawn(outline(
                    slot(-1., size.y - h - 1., size.x, h),
                    INK,
                    edge,
                    5.,
                ))
                .with_children(|badge| {
                    caption(
                        badge,
                        &self.art.body,
                        format!("{} / {}", atk, hp - p.damage),
                        h * 0.65,
                        if p.damage > 0 { FIRE } else { PALE },
                    );
                });
            }
        });
    }
}

pub(super) fn build_match_ui(
    root: &mut ChildBuilder,
    app: &mut GameAppState,
    asset_server: &AssetServer,
    images: &Assets<Image>,
    art: &Art,
) {
    // Project both sources down to the same public information boundary. Hidden
    // cards never enter the art cache or hand animation state.
    let view = if app.match_mode == MatchMode::LanGuest {
        app.lan.guest_view.clone()
    } else {
        app.match_state
            .as_ref()
            .map(|s| PlayerView::from_state_with_actions(&app.db, s, app.local_actor()))
    };
    let Some(view) = view else {
        caption(
            root,
            &art.body,
            "Waiting for the host to send the match...",
            18.,
            PALE,
        );
        spawn_btn(root, "Main menu", UiAction::BackToMenu, INK, false);
        return;
    };
    let mut faces = HashMap::new();
    for id in view
        .my_hand
        .iter()
        .chain(view.permanents.iter().map(|p| &p.card_id))
    {
        if !id.is_empty() && !faces.contains_key(id) {
            if let Some(handle) = try_load_card_art(app, asset_server, images, id) {
                faces.insert(id.clone(), handle);
            }
        }
    }
    let available = app.ui_bounds().size().floor();
    let commands = CommandBar::new(available, app.form_factor == DeviceFormFactor::Handheld);
    let scroll_height = (available.y - commands.height() - 8.).max(1.);
    let own = view
        .permanents
        .iter()
        .filter(|p| p.controller == view.viewer)
        .count();
    let l = Layout::new(
        available.x,
        scroll_height,
        view.permanents.len() - own,
        own,
        view.my_hand.len(),
    );
    let table = Table {
        app,
        art,
        view: &view,
        layout: &l,
        faces,
    };
    let status = if app.profile.play_timer.needs_idle_prompt() {
        "Make a move to keep earning booster time."
    } else if app.profile.play_timer.idle_secs >= 120 {
        "Booster time paused. Play a move to resume."
    } else {
        &app.status_banner
    };
    root.spawn((
        Node {
            width: Val::Percent(100.),
            height: Val::Px(scroll_height),
            flex_shrink: 0.,
            overflow: Overflow {
                x: OverflowAxis::Hidden,
                y: OverflowAxis::Scroll,
            },
            ..default()
        },
        navigation::ScrollArea(0),
        navigation::saved_scroll(app, 0),
    ))
    .with_children(|scroll| {
        scroll
            .spawn(Node {
                width: Val::Px(l.w),
                height: Val::Px(l.h),
                flex_shrink: 0.,
                ..default()
            })
            .with_children(|board| {
                crest(board, art, &view, view.viewer.opponent(), 0., &l);
                enemy_hand(board, art, view.opp_hand_count, &l);
                table.lane(board, view.viewer.opponent());
                phases(board, art, &view, &l, app.auto_pass);
                table.lane(board, view.viewer);
                let offset = if l.short {
                    (l.hand_height - 45.) * 0.5
                } else {
                    0.
                };
                crest(board, art, &view, view.viewer, l.local_bar + offset, &l);
                let status_rect = l.status_rect();
                board
                    .spawn((
                        slot(
                            status_rect.min.x,
                            status_rect.min.y,
                            status_rect.width(),
                            status_rect.height(),
                        ),
                        BackgroundColor(INK.with_alpha(0.76)),
                        BorderRadius::all(Val::Px(10.)),
                        ZIndex(18),
                    ))
                    .with_children(|label| {
                        caption(
                            label,
                            &art.body,
                            status,
                            if l.short {
                                11.
                            } else if l.compact {
                                12.
                            } else {
                                14.
                            },
                            PALE,
                        );
                    });
                table.hand(board);
            });
    });
    root.spawn(Node {
        width: Val::Px(commands.width),
        height: Val::Px(commands.height()),
        flex_shrink: 0.,
        ..default()
    })
    .with_children(|row| controls(row, app, &view, art, &commands));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_hand_and_controls_fit_both_rotations() {
        for (w, h) in [(360., 800.), (800., 360.), (1280., 800.), (430., 900.)] {
            let size = Vec2::new(w - 56., h - 48.);
            let commands = CommandBar::new(size, true);
            let room = size.y - commands.height() - 8.;
            let board = Layout::new(size.x, room, 3, 3, 7);
            assert!(board.h <= room + 0.5, "{w}x{h} {board:?}");
            for i in 0..7 {
                let rect = commands.rect(i);
                assert!(rect.width() >= 48. && rect.height() >= 48.);
                assert!(rect.min.x >= 0. && rect.max.x <= size.x + 0.1);
                assert!(rect.min.y >= 0. && rect.max.y <= commands.height());
            }
            assert!(board.hand_capacity >= 7);
            assert!(board.field_capacity >= 3);
            assert!(board.hand_top > board.local_field);
            assert!(board.h > board.hand_top);
        }
    }

    #[test]
    fn raised_cards_and_focus_rings_fit_above_commands_and_below_status() {
        for (w, h) in [
            (304., 490.),
            (366., 676.),
            (755., 240.),
            (880., 410.),
            (1256., 662.),
            (1920., 940.),
        ] {
            let l = Layout::new(w, h, 2, 2, 20);
            for count in 1..=l.hand_capacity {
                let width = l.hand_width(count);
                let size = Vec2::new(width, width * 1.4);
                let step = fan_step(l.hand_span, width, count);
                for row in 0..2 {
                    let top = l.hand_top + row as f32 * l.hand_height;
                    for i in 0..count {
                        let v = fan_offset(i, count);
                        let at = Vec2::new(
                            (w - width) * 0.5 + (i as f32 - (count - 1) as f32 * 0.5) * step,
                            top + 4. + v * v * 10.,
                        );
                        let zoom = l.hand_focus(row, at, size);
                        assert!((1.0..=1.19).contains(&zoom.scale));
                        let rect = Rect::from_center_size(
                            at + zoom.offset + size * 0.5,
                            size * zoom.scale + Vec2::splat(11.),
                        );
                        assert!(rect.min.x >= 0. && rect.max.x <= w);
                        assert!(rect.min.y >= l.status_rect().max.y);
                        if l.short || row > 0 {
                            assert!(rect.min.y >= top);
                        }
                        assert!(rect.max.y <= top + l.hand_height);
                    }
                }
            }
        }
    }

    #[test]
    fn large_armies_and_hands_get_scrollable_extra_rows() {
        let small = Layout::new(336., 776., 0, 1, 7);
        let full = Layout::new(336., 776., 12, 14, 15);
        assert!(full.h > small.h);
        assert!(full.local_field > small.local_field);
        assert!(full.hand_top > small.hand_top);
    }

    #[test]
    fn release_gesture_accepts_taps_and_upward_throws() {
        assert_eq!(release(Vec2::new(1., 3.), 0.1), Release::Play);
        assert_eq!(release(Vec2::new(5., -80.), 1.2), Release::Play);
        assert_eq!(release(Vec2::new(30., 4.), 0.5), Release::Return);
        assert_eq!(release(Vec2::new(-2., 90.), 0.2), Release::Return);
        assert_eq!(release(Vec2::new(3., 2.), 0.5), Release::Inspect);
    }
}
