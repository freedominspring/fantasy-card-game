//! Pack and match reveals. The screen may be reconstructed while textures arrive,
//! so the clock follows a minted serial or a match transition, never a UI entity.
use super::theater::Art;
use super::*;
use bevy::ui::{FocusPolicy, UiSystem};
use fcg_core::card::Rarity;
use std::f32::consts::{FRAC_PI_4, PI, TAU};

const GOLD: Color = Color::srgb(1.0, 0.83, 0.49);
const IVORY: Color = Color::srgb(1.0, 0.96, 0.85);
const SILVER: Color = Color::srgb(0.75, 0.81, 0.91);
const INK: Color = Color::srgba(0.035, 0.041, 0.102, 0.90);
const TRIM: Color = Color::srgba(0.88, 0.67, 0.37, 0.5);
const SETTLED: f32 = 8.0;

pub(super) fn install(app: &mut App) {
    app.add_systems(PostUpdate, animate.before(UiSystem::Layout));
}

#[derive(Default)]
struct Clock {
    screen: Option<AppScreen>,
    serial: Option<String>,
    elapsed: f32,
}

impl Clock {
    fn advance(&mut self, screen: AppScreen, serial: Option<&str>, dt: f32, reduced: bool) -> f32 {
        let entered = self.screen.replace(screen) != Some(screen);
        if screen == AppScreen::BoosterOpening && serial != self.serial.as_deref() {
            self.serial = serial.map(str::to_owned);
            self.elapsed = 0.;
        } else if entered {
            // Returning to the last pack isn't opening another one.
            self.elapsed = if screen == AppScreen::BoosterOpening && serial.is_some() {
                SETTLED
            } else {
                0.
            };
        } else {
            self.elapsed += dt;
        }
        if reduced {
            self.elapsed = SETTLED;
        }
        self.elapsed
    }
}

#[derive(Component, Clone, Copy)]
enum Motion {
    // The card is dealt from the seal, tipped edge-on, then turned face up.
    Deal {
        slot: usize,
        origin: Vec2,
    },
    Side {
        slot: usize,
        front: bool,
    },
    Halo {
        slot: usize,
        strength: f32,
    },
    Seal {
        twist: f32,
        opening: bool,
    },
    Spark {
        angle: f32,
        reach: f32,
        delay: f32,
        fall: f32,
    },
    Fan(f32),
    Title,
    Trace {
        start: Vec2,
        line: Vec2,
        delay: f32,
    },
    Rise(f32),
    Fill {
        fraction: f32,
        delay: f32,
    },
}

fn ease(t: f32) -> f32 {
    let p = t.clamp(0., 1.);
    p * p * (3. - 2. * p)
}

fn flip(slot: usize, t: f32) -> f32 {
    ease((t - 0.64 - slot as f32 * 0.094) / 0.39)
}

// Follow the pack clock, not the lifetime of a face texture. Accent every
// fifth flip in the fan and give the best rare pull its own chime.
fn reveal_sound(app: &GameAppState, previous: f32, now: f32) -> Option<&'static str> {
    let cards = &app.booster_ui.last_opened_cards;
    let revealed = |slot| flip(slot, previous) < 0.5 && flip(slot, now) >= 0.5;
    if let Some((slot, _)) = cards
        .iter()
        .enumerate()
        .filter_map(|(i, instance)| Some((i, app.db.get(&instance.card_id)?.rarity)))
        .filter(|&(_, rarity)| rarity >= Rarity::Renowned)
        .max_by_key(|&(_, rarity)| rarity)
    {
        if revealed(slot) {
            return Some("trigger_glow");
        }
    }
    (0..cards.len())
        .step_by(5)
        .any(revealed)
        .then_some("card_draw")
}

// Each motion is attached to a single UI node, including its optional texture.
#[allow(clippy::type_complexity)]
fn animate(
    time: Res<Time>,
    mut app: ResMut<GameAppState>,
    mut clock: Local<Clock>,
    mut nodes: Query<(
        Ref<Motion>,
        &mut Node,
        &mut Transform,
        &mut Visibility,
        Option<&mut ImageNode>,
    )>,
) {
    let serial = app
        .booster_ui
        .last_opened_cards
        .first()
        .map(|card| card.serial.as_str());
    let previous = clock.elapsed;
    let settled = previous >= 2.7;
    let still = app.reduced_motion;
    let t = clock.advance(app.screen, serial, time.delta_secs(), still);
    if !matches!(
        app.screen,
        AppScreen::BoosterOpening | AppScreen::VictorySummary
    ) {
        return;
    }
    if app.screen == AppScreen::BoosterOpening && !settled && t < SETTLED {
        if let Some(sound) = reveal_sound(&app, previous, t) {
            app.pending_sfx.push(sound.into());
        }
    }
    for (motion, mut node, mut tr, mut visible, image) in &mut nodes {
        // Leave completed tracks untouched. This avoids a permanent layout pass on phones.
        let live = !still
            && matches!(
                *motion,
                Motion::Fan(_) | Motion::Seal { opening: false, .. } | Motion::Halo { .. }
            );
        if settled && t >= 2.7 && !live && !motion.is_added() {
            continue;
        }
        let mut show = true;
        match *motion {
            Motion::Deal { slot, origin } => {
                let fly = ease((t - 0.23 - slot as f32 * 0.029) / 0.54);
                let turn = flip(slot, t);
                let hump = (turn * PI).sin().max(0.);
                let delta = origin * (1. - fly);
                node.left = Val::Px(delta.x);
                node.top = Val::Px(delta.y - 24. * (fly * PI).sin() - 9. * hump);
                let size = 0.89 + 0.11 * fly + 0.085 * hump;
                tr.scale = Vec3::new((PI * turn).cos().abs().max(0.012) * size, size, 1.);
                tr.rotation = Quat::from_rotation_z((slot as f32 - 6.5) * (1. - fly) * 0.022);
            }
            Motion::Side { slot, front } => {
                show = (flip(slot, t) >= 0.5) == front;
            }
            Motion::Halo { slot, strength } => {
                let age = t - (0.835 + slot as f32 * 0.094);
                show = age >= 0.;
                if let Some(mut halo) = image {
                    let pulse = if still { 0. } else { (age * 2.8).sin() * 0.06 };
                    let flash = (-age.max(0.) * 4.2).exp();
                    halo.color
                        .set_alpha((strength + pulse + flash).clamp(0., 1.));
                    tr.scale = Vec3::splat(1. + flash * 0.28);
                }
            }
            Motion::Seal { twist, opening } => {
                let spread = if opening { ease(t / 0.47) } else { 0. };
                show = spread < 1.;
                let idle = if still { 0. } else { (t * 1.6).sin() * 0.08 };
                tr.rotation = Quat::from_rotation_z(FRAC_PI_4 + twist * (idle + spread * 1.65));
                tr.scale = Vec3::splat(
                    ((1. + 0.85 * spread) * (1. - ease((spread - 0.7) / 0.3))).max(0.001),
                );
            }
            Motion::Spark {
                angle,
                reach,
                delay,
                fall,
            } => {
                let u = ((t - delay) / 1.48).clamp(0., 1.);
                show = u > 0. && u < 1.;
                let radius = reach * (1. - (1. - u).powi(3));
                node.left = Val::Px(angle.cos() * radius - 2.);
                node.top = Val::Px(angle.sin() * radius * 0.48 + fall * u * u - 2.);
                tr.rotation = Quat::from_rotation_z(angle + u * TAU);
                tr.scale = Vec3::splat(ease(u * 8.) * (1. - ease(u)));
            }
            Motion::Fan(angle) => {
                let bob = if still {
                    0.
                } else {
                    (t * 1.8 + angle * 4.).sin() * 4.
                };
                tr.rotation = Quat::from_rotation_z(angle * ease(t / 0.65));
                node.left = Val::Px(190. * angle * ease(t / 0.65));
                node.top = Val::Px(bob + angle.abs() * 115. - 11.);
            }
            Motion::Trace { start, line, delay } => {
                let p = ease((t - delay) / 0.16);
                let center = start + line * (0.5 * p);
                node.left = Val::Px(center.x - 0.5 * (line.length() + 0.7));
                node.top = Val::Px(center.y - 1.);
                tr.scale.x = p.max(0.001);
                show = p > 0.;
            }
            Motion::Title => {
                let p = ease(t / 0.58);
                tr.scale = Vec3::splat(0.72 + 0.28 * p + 0.11 * (PI * p).sin());
                node.top = Val::Px(-18. * (1. - p));
            }
            Motion::Rise(delay) => {
                let p = ease((t - delay) / 0.37);
                show = p > 0.;
                node.top = Val::Px((1. - p) * 13.);
            }
            Motion::Fill { fraction, delay } => {
                node.width = Val::Percent(fraction * 100. * ease((t - delay) / 0.85));
            }
        }
        let target = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visible != target {
            *visible = target;
        }
    }
}

fn text(value: impl Into<String>, font: &Handle<Font>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font: font.clone(),
            font_size: size,
            ..default()
        },
        TextColor(color),
        TextLayout::new_with_justify(JustifyText::Center),
        FocusPolicy::Pass,
    )
}

fn column(gap: f32) -> Node {
    Node {
        width: Val::Percent(100.),
        flex_shrink: 0.,
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: Val::Px(gap),
        ..default()
    }
}

fn row() -> Node {
    Node {
        width: Val::Percent(100.),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        flex_wrap: FlexWrap::Wrap,
        ..default()
    }
}

fn absolute(w: f32, h: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: Val::Px(w),
        height: Val::Px(h),
        ..default()
    }
}

fn glow(root: &mut ChildBuilder, art: &Art, size: Vec2, color: Color) {
    root.spawn((
        absolute(size.x, size.y),
        ImageNode::new(art.glow.clone()).with_color(color),
        FocusPolicy::Pass,
    ));
}

// The root sits at the center of the title or the point where the pack breaks.
fn sparks(root: &mut ChildBuilder, color: Color, reach: f32, fall: f32, delay: f32) {
    root.spawn((absolute(0., 0.), FocusPolicy::Pass, ZIndex(2)))
        .with_children(|origin| {
            for i in 0..38 {
                let n = i as f32;
                let size = 2. + (i % 4) as f32;
                origin.spawn((
                    absolute(size, size * 1.7),
                    BackgroundColor(if i % 3 == 0 { IVORY } else { color }),
                    FocusPolicy::Pass,
                    Motion::Spark {
                        angle: n * 2.399_963,
                        reach: reach * (0.42 + 0.58 * ((i * 17) % 37) as f32 / 37.),
                        delay: delay + 0.018 * (i % 11) as f32,
                        fall,
                    },
                ));
            }
        });
}

fn seal(root: &mut ChildBuilder, opening: bool) {
    for (width, twist) in [(53., 1.), (42., -1.), (18., 1.)] {
        root.spawn((
            Node {
                border: UiRect::all(Val::Px(1.5)),
                ..absolute(width, width)
            },
            BackgroundColor(if width < 20. { GOLD } else { INK }),
            BorderColor(GOLD),
            Motion::Seal { twist, opening },
            FocusPolicy::Pass,
            ZIndex(1),
        ));
    }
}

fn bar(root: &mut ChildBuilder, fraction: f32, color: Color, delay: f32) {
    let fraction = fraction.clamp(0., 1.);
    root.spawn((
        Node {
            width: Val::Percent(85.),
            max_width: Val::Px(478.),
            height: Val::Px(6.),
            ..default()
        },
        BackgroundColor(Color::srgb(0.14, 0.16, 0.26)),
    ))
    .with_children(|track| {
        track.spawn((
            Node {
                width: Val::Percent(100. * fraction),
                height: Val::Percent(100.),
                ..default()
            },
            Motion::Fill { fraction, delay },
            BackgroundColor(color),
        ));
    });
}

fn rarity_tint(rarity: Rarity) -> Color {
    match rarity {
        Rarity::Basic => SILVER,
        Rarity::Folk => Color::srgb(0.57, 0.90, 0.77),
        Rarity::Choice => Color::srgb(0.44, 0.76, 1.),
        Rarity::Renowned => Color::srgb(0.85, 0.6, 1.),
        Rarity::Crown => GOLD,
    }
}

fn ready_pack(col: &mut ChildBuilder, art: &Art, height: f32, width: f32) {
    let card_h = (height * 0.41).clamp(144., 312.).min(width * 0.8);
    let card_w = card_h / 1.4;
    col.spawn(Node {
        height: Val::Px(card_h + 70.),
        ..row()
    })
    .with_children(|fan| {
        glow(
            fan,
            art,
            Vec2::splat((card_h * 1.6).min(width)),
            GOLD.with_alpha(0.53),
        );
        fan.spawn((
            Node {
                width: Val::Px(card_w),
                height: Val::Px(card_h),
                ..row()
            },
            FocusPolicy::Pass,
        ))
        .with_children(|stack| {
            for angle in [-0.21, 0.21, 0.] {
                stack.spawn((
                    absolute(card_w, card_h),
                    ImageNode::new(art.back.clone()),
                    Motion::Fan(angle),
                    FocusPolicy::Pass,
                ));
            }
            seal(stack, false);
        });
    });
}

fn grid_size(width: f32, height: f32) -> (usize, f32, f32) {
    let columns = if width >= 750. {
        7
    } else if width >= 520. {
        4
    } else if width >= 405. {
        3
    } else {
        2
    };
    let tile = (width / columns as f32).floor().min(190.);
    let max_face = if columns == 7 {
        ((height - 335.) / 2.8).clamp(74., 158.)
    } else {
        124.
    };
    (columns, tile, (tile - 20.).min(max_face).max(56.))
}

pub(super) fn build_booster_ui(
    root: &mut ChildBuilder,
    app: &mut GameAppState,
    asset_server: &AssetServer,
    images: &Assets<Image>,
    art: &Art,
) {
    let pending = app.profile.total_pending_boosters();
    let secs = app.profile.booster_timer_secs();
    let opened = app.booster_ui.last_opened_cards.clone();
    let mut art_map = HashMap::new();
    for inst in &opened {
        if let Some(h) = try_load_card_art(app, asset_server, images, &inst.card_id) {
            art_map.insert(inst.card_id.clone(), h);
        }
    }
    let bounds = app.ui_bounds();
    let width = (bounds.width() - 4.).max(180.);
    let height = bounds.height();
    let (columns, tile, face) = grid_size(width, height);
    let tile_h = face * 1.4 + 78.;
    root.spawn(column(6.)).with_children(|col| {
        col.spawn(text("Booster packs", &art.serif, 34., GOLD));
        col.spawn(text(
            format!(
                "14 cards per pack   |   Active play  {:02}:{:02} / 30:00",
                secs / 60,
                secs % 60
            ),
            &art.body,
            15.,
            IVORY,
        ));
        let short = height < 480.;
        if opened.is_empty() {
            bar(col, secs as f32 / 1800., GOLD, 0.1);
            if !short {
                ready_pack(col, art, height, width);
            }
        }
        col.spawn(row()).with_children(|controls| {
            spawn_btn(
                controls,
                &format!("Open pack  ({pending} ready)"),
                UiAction::CrackBoosterPack,
                if pending > 0 {
                    Color::srgb(0.62, 0.40, 0.14)
                } else {
                    Color::srgb(0.26, 0.26, 0.30)
                },
                pending > 0,
            );
            spawn_btn(
                controls,
                "Main menu",
                UiAction::BackToMenu,
                Color::srgb(0.28, 0.30, 0.38),
                false,
            );
        });
        let status: &str = if app.booster_ui.status_message.is_empty() {
            "Earn a pack every 30 minutes of active play."
        } else {
            &app.booster_ui.status_message
        };
        col.spawn(text(status, &art.body, 14., SILVER));
        if opened.is_empty() {
            if short {
                ready_pack(col, art, height, width);
            }
            return;
        }

        let count = opened.len();
        let origin_y = if count > columns && !short {
            0.5 * tile_h
        } else {
            0.
        };
        let mut grid_node = row();
        grid_node.width = Val::Px(tile * columns as f32);
        col.spawn(grid_node).with_children(|grid| {
            for (slot, inst) in opened.iter().enumerate() {
                let Some(card) = app.db.get(&inst.card_id) else {
                    continue;
                };
                let color = rarity_tint(card.rarity);
                let strength = match card.rarity {
                    Rarity::Crown => 0.92,
                    Rarity::Renowned => 0.72,
                    Rarity::Choice => 0.47,
                    _ => 0.24,
                };
                let row_count = (count - slot / columns * columns).min(columns);
                let center_x = (row_count as f32 - 1.) * 0.5 * tile;
                let origin = Vec2::new(
                    center_x - (slot % columns) as f32 * tile,
                    origin_y - (slot / columns) as f32 * tile_h,
                );
                grid.spawn((
                    Button,
                    UiAction::InspectCard(inst.card_id.clone()),
                    Node {
                        width: Val::Px(tile - 6.),
                        height: Val::Px(tile_h - 6.),
                        margin: UiRect::all(Val::Px(3.)),
                        border: UiRect::all(Val::Px(1.)),
                        padding: UiRect::all(Val::Px(4.)),
                        ..column(2.)
                    },
                    BackgroundColor(INK),
                    BorderColor(color.with_alpha(0.55)),
                    // Outgoing cards pass over the ones still waiting at the seal.
                    ZIndex(-(slot as i32)),
                ))
                .with_children(|item| {
                    item.spawn((
                        Node {
                            height: Val::Px(face * 1.4),
                            ..row()
                        },
                        FocusPolicy::Pass,
                    ))
                    .with_children(|stage| {
                        stage.spawn((
                            absolute(tile + 14., face * 1.65),
                            ImageNode::new(art.glow.clone()).with_color(color),
                            Motion::Halo { slot, strength },
                            FocusPolicy::Pass,
                        ));
                        stage
                            .spawn((
                                Node {
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    width: Val::Px(face),
                                    height: Val::Px(face * 1.4),
                                    ..default()
                                },
                                Motion::Deal { slot, origin },
                                FocusPolicy::Pass,
                            ))
                            .with_children(|pivot| {
                                pivot.spawn((
                                    absolute(face, face * 1.4),
                                    Motion::Side { slot, front: false },
                                    ImageNode::new(art.back.clone()),
                                    FocusPolicy::Pass,
                                ));
                                let front = Motion::Side { slot, front: true };
                                if let Some(texture) = art_map.get(&inst.card_id) {
                                    pivot.spawn((
                                        absolute(face, face * 1.4),
                                        front,
                                        ImageNode::new(texture.clone()),
                                        FocusPolicy::Pass,
                                    ));
                                } else {
                                    pivot.spawn((text(&card.name, &art.serif, 15., IVORY), front));
                                }
                            });
                    });
                    item.spawn((
                        column(0.),
                        Motion::Side { slot, front: true },
                        FocusPolicy::Pass,
                    ))
                    .with_children(|info| {
                        info.spawn(text(
                            format!("#{}   {:?}", card.id, card.rarity),
                            &art.body,
                            12.,
                            color,
                        ));
                        info.spawn(text(&card.name, &art.body, 13., IVORY));
                        info.spawn(text(
                            app.profile.format_supply_badge(card),
                            &art.body,
                            10.,
                            SILVER,
                        ));
                    });
                });
            }
            grid.spawn((
                Node {
                    top: Val::Px(origin_y + face * 0.7 + 8.),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..absolute(0., 0.)
                },
                FocusPolicy::Pass,
                ZIndex(3),
            ))
            .with_children(|center| {
                seal(center, true);
                sparks(center, GOLD, width.min(620.) * 0.41, 87., 0.21);
            });
        });
    });
}

fn results_controls(root: &mut ChildBuilder, vs: &VictoryScreenState) {
    root.spawn(row()).with_children(|controls| {
        let rematch = match vs.mode {
            MatchMode::LanHost | MatchMode::LanGuest => "Return to LAN lobby",
            _ => "Rematch",
        };
        for (caption, action, color) in [
            (
                rematch,
                VictoryButton::Rematch,
                Color::srgb(0.20, 0.46, 0.28),
            ),
            (
                "Campaign",
                VictoryButton::ContinueCampaign,
                Color::srgb(0.24, 0.38, 0.56),
            ),
            (
                "Main menu",
                VictoryButton::BackToMenu,
                Color::srgb(0.32, 0.32, 0.38),
            ),
        ] {
            spawn_btn(
                controls,
                caption,
                UiAction::VictoryButton(action),
                color,
                vs.selected_button() == action,
            );
        }
    });
}

// Plot the life totals from both perspectives on one shared scale. Long games
// use at most 48 segments per player and always include the final observation.
fn life_graph(root: &mut ChildBuilder, stats: &MatchStats, art: &Art, width: f32) {
    let samples = &stats.life_graph;
    let Some(last) = samples.last() else { return };
    if samples.len() < 2 {
        return;
    }
    let max_life = samples
        .iter()
        .map(|p| p.my_life.max(p.opp_life))
        .max()
        .unwrap_or(20)
        .max(1) as f32;
    let count = (samples.len() - 1).min(48);
    let height = 48.;
    let friendly = Color::srgb(0.48, 0.91, 0.95);
    let enemy = Color::srgb(1., 0.53, 0.42);
    root.spawn(row()).with_children(|labels| {
        labels.spawn(text(
            format!("Your life  {}    ", last.my_life),
            &art.body,
            14.,
            friendly,
        ));
        labels.spawn(text(
            format!("Opponent  {}", last.opp_life),
            &art.body,
            14.,
            enemy,
        ));
    });
    root.spawn((
        Node {
            width: Val::Px(width),
            height: Val::Px(height),
            ..default()
        },
        BackgroundColor(Color::srgba(0.02, 0.025, 0.07, 0.64)),
    ))
    .with_children(|graph| {
        for i in 1..4 {
            graph.spawn((
                Node {
                    top: Val::Px(height * i as f32 / 4.),
                    left: Val::Px(0.),
                    ..absolute(width, 1.)
                },
                BackgroundColor(SILVER.with_alpha(0.13)),
                FocusPolicy::Pass,
            ));
        }
        for (ours, color) in [(false, enemy), (true, friendly)] {
            let point = |i: usize| {
                let sample = samples[i * (samples.len() - 1) / count];
                let life = if ours {
                    sample.my_life
                } else {
                    sample.opp_life
                };
                Vec2::new(
                    width * i as f32 / count as f32,
                    4. + (height - 8.) * (1. - life.max(0) as f32 / max_life),
                )
            };
            for i in 0..count {
                let start = point(i);
                let line = point(i + 1) - start;
                let length = line.length();
                graph.spawn((
                    Node {
                        left: Val::Px(start.x + (line.x - length) / 2.),
                        top: Val::Px(start.y + line.y / 2. - 1.),
                        ..absolute(length + 0.7, 2.)
                    },
                    BackgroundColor(color),
                    Transform::from_rotation(Quat::from_rotation_z(line.y.atan2(line.x))),
                    Motion::Trace {
                        start,
                        line,
                        delay: 0.38 + i as f32 * 0.84 / count as f32,
                    },
                    FocusPolicy::Pass,
                ));
            }
        }
    });
}

pub(super) fn build_victory_ui(root: &mut ChildBuilder, app: &GameAppState, art: &Art) {
    let Some(vs) = &app.victory_state else { return };
    let stats = &vs.stats;
    let (title, tint, fall) = match stats.outcome {
        MatchOutcome::Victory => ("VICTORY", GOLD, 59.),
        MatchOutcome::Defeat => ("DEFEAT", Color::srgb(1., 0.49, 0.36), 151.),
        MatchOutcome::Draw => ("DRAW", Color::srgb(0.67, 0.82, 1.), 94.),
    };
    let bounds = app.ui_bounds();
    let width = (bounds.width() - 4.).clamp(180., 756.);
    let short = bounds.height() < 526.;
    let narrow = width < 510.;
    let title_size = if short {
        38.
    } else if narrow {
        44.
    } else {
        66.
    };
    let played = |kind| {
        stats
            .cards_played_by_type
            .get(&kind)
            .copied()
            .unwrap_or_default()
    };
    let mvp = stats
        .mvp_card
        .as_ref()
        .map(|card| format!("MVP   {}  |  {} damage", card.name, card.damage_dealt))
        .unwrap_or_else(|| "MVP   None".to_owned());

    root.spawn(column(if short { 3. } else { 9. }))
        .with_children(|col| {
            col.spawn(Node {
                height: Val::Px(title_size * 1.55),
                ..row()
            })
            .with_children(|crest| {
                glow(
                    crest,
                    art,
                    Vec2::new(width * 0.9, title_size * 2.7),
                    tint.with_alpha(0.39),
                );
                crest.spawn((text(title, &art.serif, title_size, tint), Motion::Title));
                sparks(crest, tint, width * 0.43, fall, 0.12);
            });
            if !app.combat_report.is_empty() {
                col.spawn(text(
                    format!("Last combat  •  {}", app.combat_report),
                    &art.body,
                    16.,
                    GOLD,
                ));
            }
            if short {
                results_controls(col, vs);
            }
            col.spawn((
                Node {
                    width: Val::Px(width),
                    padding: UiRect::axes(Val::Px(12.), Val::Px(if short { 8. } else { 16. })),
                    border: UiRect::all(Val::Px(1.)),
                    ..column(7.)
                },
                BackgroundColor(INK),
                BorderColor(TRIM),
            ))
            .with_children(|plate| {
                plate.spawn((
                    text(
                        format!(
                            "{} turns    |    {}m {:02}s",
                            stats.turns_played,
                            stats.duration_secs / 60,
                            stats.duration_secs % 60
                        ),
                        &art.body,
                        15.,
                        SILVER,
                    ),
                    Motion::Rise(0.08),
                ));
                plate.spawn(row()).with_children(|metrics| {
                    for (i, (label, value)) in [
                        ("Dealt", stats.damage_dealt),
                        ("Taken", stats.damage_taken),
                        ("Largest hit", stats.largest_hit),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        metrics
                            .spawn((
                                Node {
                                    width: Val::Percent(33.),
                                    ..column(0.)
                                },
                                Motion::Rise(0.12 + i as f32 * 0.075),
                            ))
                            .with_children(|metric| {
                                metric.spawn(text(
                                    value.to_string(),
                                    &art.serif,
                                    if narrow { 24. } else { 29. },
                                    tint,
                                ));
                                metric.spawn(text(label, &art.body, 14., IVORY));
                            });
                    }
                });
                life_graph(plate, stats, art, (width - 44.).min(475.));
                plate
                    .spawn((column(3.), Motion::Rise(0.31)))
                    .with_children(|details| {
                        for line in [
                            format!(
                                "Played   {} lands, {} soldiers, {} spells, {} relics",
                                played(CardType::Land),
                                played(CardType::Soldier),
                                stats.spells_cast,
                                played(CardType::Relic)
                            ),
                            format!(
                                "Soldiers lost  {}    |    Enemies destroyed  {}",
                                stats.soldiers_lost, stats.soldiers_destroyed
                            ),
                            format!(
                                "Crystals stored  {}    |    Spent  {}",
                                stats.crystals_stored, stats.crystals_spent
                            ),
                        ] {
                            details.spawn(text(line, &art.body, 14., SILVER));
                        }
                        details.spawn(text(mvp, &art.body, 15., IVORY));
                    });
                plate.spawn((
                    text(
                        format!(
                            "+{} XP    |    Level {} to {}    |    {} / {} XP",
                            stats.xp_earned,
                            stats.level_before,
                            stats.level_after,
                            stats.xp_in_level,
                            stats.xp_for_next_level
                        ),
                        &art.body,
                        16.,
                        GOLD,
                    ),
                    Motion::Rise(0.46),
                ));
                bar(
                    plate,
                    stats.xp_in_level as f32 / stats.xp_for_next_level.max(1) as f32,
                    GOLD,
                    0.5,
                );
                plate.spawn(text(
                    format!(
                        "Next booster   {:02}:{:02} / 30:00",
                        stats.booster_timer_secs / 60,
                        stats.booster_timer_secs % 60
                    ),
                    &art.body,
                    14.,
                    SILVER,
                ));
                bar(
                    plate,
                    stats.booster_progress_pct / 100.,
                    Color::srgb(0.56, 0.72, 1.),
                    0.64,
                );
                if let Some(error) = &app.save_error {
                    plate.spawn(text(error, &art.body, 15., Color::srgb(1., 0.55, 0.46)));
                } else if !app.reward_summary.is_empty() {
                    plate.spawn((
                        text(&app.reward_summary, &art.body, 15., IVORY),
                        Motion::Rise(0.74),
                    ));
                }
            });
            if !short {
                results_controls(col, vs);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_follows_minted_pack_even_across_screen_rebuilds() {
        let mut clock = Clock::default();
        let packs = AppScreen::BoosterOpening;
        assert_eq!(clock.advance(packs, Some("first"), 0.2, false), 0.);
        assert_eq!(clock.advance(packs, Some("first"), 1., false), 1.);
        // Returning from the main menu must not replay an earlier reveal.
        clock.advance(AppScreen::MainMenu, Some("first"), 0.5, false);
        assert_eq!(clock.advance(packs, Some("first"), 0.5, false), SETTLED);
        assert_eq!(clock.advance(packs, Some("second"), 0.2, false), 0.);
        assert_eq!(
            clock.advance(AppScreen::VictorySummary, Some("second"), 0.2, false),
            0.
        );
    }

    #[test]
    fn turns_are_staggered_and_reduced_motion_reveals_every_face() {
        let mut clock = Clock::default();
        let packs = AppScreen::BoosterOpening;
        let t = clock.advance(packs, Some("pack"), 0.1, false);
        assert_eq!(flip(0, t), 0.);
        assert_eq!(flip(0, 1.2), 1.);
        assert_eq!(flip(13, 1.2), 0.);
        let end = clock.advance(packs, Some("pack"), 0.05, true);
        for slot in 0..14 {
            assert_eq!(flip(slot, end), 1.);
        }
    }

    #[test]
    fn real_nodes_swap_sides_and_stay_revealed_after_texture_arrival() {
        let mut state = GameAppState::new(DeviceFormFactor::Handheld, 360, 800);
        state.screen = AppScreen::BoosterOpening;
        state.reduced_motion = false;
        let mut rare = state.profile.collection.owned[0].clone();
        rare.card_id = "0003".into();
        state.booster_ui.last_opened_cards.push(rare);
        let mut game = App::new();
        game.insert_resource(state)
            .insert_resource(Time::<()>::default());
        install(&mut game);
        let side = |front| (Node::default(), Motion::Side { slot: 0, front });
        let face = game.world_mut().spawn(side(true)).id();
        let back = game.world_mut().spawn(side(false)).id();
        game.update();
        assert_eq!(
            game.world().get::<Visibility>(face),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            game.world().get::<Visibility>(back),
            Some(&Visibility::Inherited)
        );
        game.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(3));
        game.update();
        assert_eq!(
            game.world().get::<Visibility>(face),
            Some(&Visibility::Inherited)
        );
        assert_eq!(
            game.world().get::<Visibility>(back),
            Some(&Visibility::Hidden)
        );
        // A rebuilt back starts with inherited visibility until its first animation tick.
        let replacement = game.world_mut().spawn(side(false)).id();
        game.update();
        assert_eq!(
            game.world().get::<Visibility>(replacement),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            game.world().resource::<GameAppState>().pending_sfx,
            ["trigger_glow"]
        );
    }

    #[test]
    fn grid_reserves_space_for_both_phone_orientations_and_desktop() {
        for (width, height) in [(332., 776.), (772., 336.), (1248., 774.)] {
            let (columns, tile, face) = grid_size(width, height);
            assert!(columns as f32 * tile <= width);
            assert!(face + 16. <= tile);
            assert!(face >= 56.);
        }
    }
}
