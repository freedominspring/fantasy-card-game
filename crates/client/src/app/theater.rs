//! Scene lighting, screen transitions and shared controls. Background effects
//! run independently from the UI tree so refreshing a label cannot restart them.
use super::*;
use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::ui::{CalculatedClip, FocusPolicy, UiSystem};

#[derive(Resource, Default)]
pub(super) struct Art {
    pub(super) serif: Handle<Font>,
    pub(super) body: Handle<Font>,
    pub(super) back: Handle<Image>,
    pub(super) glow: Handle<Image>,
    table: Handle<Image>,
    upright: Handle<Image>,
    city: Handle<Image>,
}

const GOLD: Color = Color::srgb(0.97, 0.82, 0.54);
const IVORY: Color = Color::srgb(1., 0.96, 0.84);
const SEA: Color = Color::srgb(0.58, 0.89, 0.85);
const INK: Color = Color::srgb(0.042, 0.092, 0.134);

pub(super) fn install(app: &mut App) {
    app.add_systems(Last, sync_visible_shadows);
    app.add_systems(Startup, load).add_systems(
        PostUpdate,
        (lighting, style_labels, interact).before(UiSystem::Layout),
    );
}

// Bevy UI 0.15.3 retries the same item forever when prepare_shadows
// encounters a fully clipped shadow. Keep the desired style separate from
// the render component so scrolling back restores the current animation.
#[derive(Component)]
#[require(BoxShadow)]
pub(super) struct ShadowStyle(pub(super) BoxShadow);

// Last runs after layout, transform propagation and clip updates, before
// render extraction. Bevy skips transparent shadows during extraction.
fn sync_visible_shadows(
    mut nodes: Query<(
        &ShadowStyle,
        &GlobalTransform,
        Option<&CalculatedClip>,
        &mut BoxShadow,
    )>,
) {
    for (style, transform, clip, mut rendered) in &mut nodes {
        let mut shadow = style.0;
        let center = transform.translation().truncate();
        let axes = transform.affine().matrix3;
        let visible = clip.is_none_or(|bounds| {
            let rect = bounds.clip;
            rect.width() > 0. && rect.height() > 0. && rect.contains(center)
        });
        if !visible || axes.x_axis.x <= 0. || axes.y_axis.y <= 0. {
            shadow.color = Color::NONE;
        }
        rendered.set_if_neq(shadow);
    }
}

fn load(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut fonts: ResMut<Assets<Font>>,
) {
    let mut texture = |bytes: &[u8], ext: &str| {
        images.add(
            Image::from_buffer(
                bytes,
                ImageType::Extension(ext),
                CompressedImageFormats::NONE,
                true,
                ImageSampler::linear(),
                RenderAssetUsages::RENDER_WORLD,
            )
            .expect("embedded illustration"),
        )
    };
    let mut font =
        |data: &[u8]| fonts.add(Font::try_from_bytes(data.to_vec()).expect("embedded typeface"));
    let art = Art {
        serif: font(include_bytes!("../../ui/Marcellus-Regular.ttf")),
        body: font(include_bytes!("../../ui/Lato-Bold.ttf")),
        back: texture(include_bytes!("../../ui/back.png"), "png"),
        glow: texture(include_bytes!("../../ui/glow.png"), "png"),
        city: texture(include_bytes!("../../ui/citadel.webp"), "webp"),
        upright: texture(include_bytes!("../../ui/upright.webp"), "webp"),
        table: texture(include_bytes!("../../ui/table.webp"), "webp"),
    };
    let full = Node {
        width: Val::Percent(100.),
        height: Val::Percent(100.),
        position_type: PositionType::Absolute,
        ..default()
    };
    commands
        .spawn((full.clone(), GlobalZIndex(-100), FocusPolicy::Pass))
        .with_children(|layer| {
            layer.spawn((
                Scenery::Painting,
                full.clone(),
                ImageNode::new(art.city.clone()),
                FocusPolicy::Pass,
            ));
            for i in 0..4 {
                layer.spawn((
                    Scenery::Flame(i),
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    ImageNode::new(art.glow.clone()),
                    FocusPolicy::Pass,
                ));
            }
            for i in 0..44 {
                layer.spawn((
                    Scenery::Ember(i),
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    ImageNode::new(art.glow.clone()),
                    FocusPolicy::Pass,
                ));
            }
        });
    commands.spawn((
        Transition,
        full,
        GlobalZIndex(200),
        BackgroundColor(Color::NONE),
        FocusPolicy::Pass,
    ));
    commands.insert_resource(art);
}

#[derive(Component)]
enum Scenery {
    Painting,
    Flame(usize),
    Ember(usize),
}
#[derive(Component)]
struct Transition;

#[derive(Default)]
struct SceneClock {
    screen: Option<AppScreen>,
    elapsed: f32,
    night: f32,
}

// Torches align with the painting and breathe independently. The city uses a
// cover crop shifted toward the illuminated towers on a tall display.
fn bounds(w: f32, h: f32, table: bool) -> (f32, f32, f32, f32) {
    if table {
        return (0., 0., w, h);
    }
    let a = 1672. / 941.;
    let width = w.max(h * a);
    let height = h.max(w / a);
    ((w - width) * 0.82, (h - height) * 0.43, width, height)
}

fn lighting(
    time: Res<Time>,
    app: Res<GameAppState>,
    art: Res<Art>,
    mut clock: Local<SceneClock>,
    mut scene: Query<(&Scenery, &mut Node, &mut ImageNode)>,
    mut curtain: Query<&mut BackgroundColor, With<Transition>>,
) {
    let table = app.screen == AppScreen::Match;
    let menu = app.screen == AppScreen::MainMenu;
    let (w, h) = app.viewport;
    let (x, y, sw, sh) = bounds(w, h, table);
    let dt = time.delta_secs();
    if clock.screen.replace(app.screen) != Some(app.screen) {
        clock.elapsed = 0.;
    }
    clock.elapsed += dt;
    let t = if app.reduced_motion {
        0.
    } else {
        time.elapsed_secs()
    };
    let phase = if app.match_mode == MatchMode::LanGuest {
        app.lan.guest_view.as_ref().map(|v| v.time_of_day)
    } else {
        app.match_state.as_ref().map(|s| s.time_of_day)
    };
    let night = if table && phase == Some(fcg_core::state::TimeOfDay::Night) {
        1.
    } else {
        0.
    };
    let speed = if app.reduced_motion {
        1.
    } else {
        1. - (-dt * 2.3).exp()
    };
    clock.night += (night - clock.night) * speed;
    for mut bg in &mut curtain {
        let opacity = if app.reduced_motion {
            0.
        } else {
            0.72 * (1. - clock.elapsed / 0.32).max(0.).powi(2)
        };
        bg.0 = INK.with_alpha(opacity);
    }
    let torches = if table && w < h {
        [
            (0.058, 0.031),
            (0.942, 0.031),
            (0.054, 0.955),
            (0.946, 0.955),
        ]
    } else if table {
        [
            (0.043, 0.074),
            (0.957, 0.074),
            (0.043, 0.905),
            (0.957, 0.905),
        ]
    } else {
        [
            (0.722, 0.746),
            (0.886, 0.636),
            (0.963, 0.801),
            (0.912, 0.263),
        ]
    };
    for (part, mut node, mut image) in &mut scene {
        let (left, top, width, height, color) = match *part {
            Scenery::Painting => {
                let source = if table && w < h {
                    &art.upright
                } else if table {
                    &art.table
                } else {
                    &art.city
                };
                if image.image != *source {
                    image.image = source.clone();
                }
                let color = if table {
                    Color::srgb(1. - 0.34 * clock.night, 1. - 0.17 * clock.night, 1.)
                } else if menu && !app.show_settings {
                    if w < h {
                        Color::srgb(0.63, 0.68, 0.78)
                    } else {
                        Color::WHITE
                    }
                } else {
                    Color::srgb(0.27, 0.32, 0.38)
                };
                (x, y, sw, sh, color)
            }
            Scenery::Flame(i) => {
                let (u, v) = torches[i];
                let flicker =
                    (7.3 * t + i as f32 * 2.).sin() * 0.06 + (3.1 * t + i as f32).cos() * 0.08;
                let size = sw.min(sh * 1.7) * (0.16 + flicker * 0.23);
                let a = if table || menu { 0.36 + flicker } else { 0.05 };
                (
                    x + u * sw - size * 0.5,
                    y + v * sh - size * 0.5,
                    size,
                    size,
                    Color::srgba(1., 0.47, 0.09, a),
                )
            }
            Scenery::Ember(i) => {
                let (u, v) = torches[i % 4];
                let seed = i as f32 * 31.73;
                let life = (seed * 1.87 + t * (0.19 + 0.085 * seed.sin())).fract();
                let size = 4. + (seed.sin() + 1.) * 3.5;
                let drift = life * (seed.sin() * 49. + (t * 1.3 + seed).sin() * 18.);
                let height = life * (94. + 86. * seed.cos());
                let a = if app.reduced_motion || (!menu && !table) {
                    0.
                } else {
                    (life * std::f32::consts::PI).sin()
                };
                (
                    x + u * sw + drift,
                    y + v * sh - height,
                    size,
                    size,
                    Color::srgba(1., 0.78, 0.37, a),
                )
            }
        };
        node.left = Val::Px(left);
        node.top = Val::Px(top);
        node.width = Val::Px(width);
        node.height = Val::Px(height);
        image.color = color;
    }
}

fn style_labels(art: Res<Art>, mut labels: Query<&mut TextFont, Added<TextFont>>) {
    for mut text in &mut labels {
        if text.font == Handle::default() {
            text.font = if text.font_size >= 18. {
                art.serif.clone()
            } else {
                art.body.clone()
            };
        }
    }
}

#[derive(Component)]
pub(super) struct ButtonSpring {
    base: Color,
    amount: f32,
}
impl ButtonSpring {
    pub(super) fn new(base: Color) -> Self {
        Self {
            base: base.mix(&INK, 0.42),
            amount: 0.,
        }
    }
}

fn interact(
    time: Res<Time>,
    app: Res<GameAppState>,
    mut buttons: Query<(
        &Interaction,
        &mut ButtonSpring,
        Has<navigation::FocusHighlight>,
        &mut BackgroundColor,
        &mut Transform,
    )>,
) {
    let blend = if app.reduced_motion {
        1.
    } else {
        1. - (-18. * time.delta_secs()).exp()
    };
    for (state, mut spring, focused, mut bg, mut transform) in &mut buttons {
        let target = match state {
            _ if focused && *state != Interaction::Pressed => 1.,
            Interaction::Hovered if !app.controller_mode() => 1.,
            Interaction::Pressed => -1.,
            _ => 0.,
        };
        spring.amount += (target - spring.amount) * blend;
        bg.0 = if focused && app.controller_mode() {
            spring.base.mix(&SEA, spring.amount.abs() * 0.28)
        } else {
            spring.base.mix(&GOLD, spring.amount.abs() * 0.19)
        };
        let scale = if app.reduced_motion {
            1.
        } else {
            1. + 0.023 * spring.amount
        };
        transform.scale = Vec3::new(scale, scale, 1.);
    }
}

fn label(
    parent: &mut ChildBuilder,
    text: impl Into<String>,
    font: &Handle<Font>,
    size: f32,
    color: Color,
) {
    parent.spawn((
        Text::new(text.into()),
        TextFont {
            font: font.clone(),
            font_size: size,
            ..default()
        },
        TextColor(color),
        TextLayout::new_with_justify(JustifyText::Center),
    ));
}

fn line(parent: &mut ChildBuilder, width: f32, color: Color) {
    parent.spawn((
        Node {
            width: Val::Percent(width),
            height: Val::Px(1.),
            ..default()
        },
        BackgroundColor(color),
    ));
}

fn choice(
    row: &mut ChildBuilder,
    name: &str,
    action: UiAction,
    width: f32,
    primary: bool,
    short: bool,
    art: &Art,
) {
    let base = if primary {
        Color::srgb(0.08, 0.39, 0.39)
    } else {
        Color::srgb(0.06, 0.155, 0.214)
    };
    row.spawn((
        Button,
        action,
        ButtonSpring::new(base),
        Node {
            width: Val::Percent(width),
            min_height: Val::Px(if short {
                33.
            } else if primary {
                53.
            } else {
                43.
            }),
            padding: UiRect::axes(Val::Px(3.), Val::Px(4.)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(if primary { 2. } else { 1. })),
            ..default()
        },
        BackgroundColor(base),
        BorderColor(if primary {
            GOLD
        } else {
            Color::srgb(0.57, 0.48, 0.32)
        }),
        BorderRadius::all(Val::Px(5.)),
        ShadowStyle(BoxShadow {
            color: Color::srgba(0.01, 0.02, 0.03, 0.64),
            x_offset: Val::ZERO,
            y_offset: Val::Px(4.),
            blur_radius: Val::Px(9.),
            ..default()
        }),
    ))
    .with_children(|button| {
        let size = if short {
            14.
        } else if primary {
            22.
        } else {
            16.
        };
        label(
            button,
            name,
            if primary { &art.serif } else { &art.body },
            size,
            IVORY,
        );
    });
}
fn row(parent: &mut ChildBuilder, children: impl FnOnce(&mut ChildBuilder)) {
    parent
        .spawn(Node {
            width: Val::Percent(100.),
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(children);
}

fn settings(col: &mut ChildBuilder, app: &GameAppState, art: &Art) {
    if app.pad_settings.open {
        return pad_settings::build(col, app, art);
    }
    let audio = &app.audio_settings;
    label(col, "Settings", &art.serif, 30., GOLD);
    choice(
        col,
        "Controller",
        UiAction::Pad(pad_settings::Action::Open),
        100.,
        false,
        true,
        art,
    );
    for (title, vol, make) in [
        (
            "Master",
            audio.master_volume,
            UiAction::AdjustMaster as fn(f32) -> UiAction,
        ),
        ("Effects", audio.sfx_volume, UiAction::AdjustSfx),
        ("Music", audio.music_volume, UiAction::AdjustMusic),
    ] {
        row(col, |r| {
            choice(r, "-", make(-0.1), 19., false, true, art);
            label(
                r,
                format!("{}    {:.0}%", title, vol * 100.),
                &art.body,
                15.,
                IVORY,
            );
            choice(r, "+", make(0.1), 19., false, true, art);
        });
    }
    row(col, |r| {
        choice(
            r,
            if audio.muted { "Unmute" } else { "Mute" },
            UiAction::ToggleMute,
            32.,
            false,
            true,
            art,
        );
        choice(
            r,
            if app.reduced_motion {
                "Motion · Reduced"
            } else {
                "Motion · Full"
            },
            UiAction::ToggleMotion,
            66.,
            false,
            true,
            art,
        );
    });
    choice(
        col,
        &format!("Preview layout · {:?}", app.layout.profile),
        UiAction::CycleLayoutPreview,
        100.,
        false,
        true,
        art,
    );
    choice(col, "Back", UiAction::ToggleSettings, 100., true, true, art);
}

pub(super) fn menu(root: &mut ChildBuilder, app: &GameAppState, art: &Art) {
    let bounds = app.ui_bounds();
    let (w, h) = (bounds.width(), bounds.height());
    let short = h < 566.;
    let portrait = h > w || w < 630.;
    let sidebar = if portrait {
        (w - 16.).min(430.)
    } else {
        (w * 0.40).clamp(340., 456.)
    };
    let progress = &app.profile.progress;
    let pending = app.profile.total_pending_boosters();
    let seconds = app.profile.booster_timer_secs();
    let gap = if short { 4. } else { 9. };
    root.spawn(Node {
        width: Val::Px(sidebar),
        max_width: Val::Percent(100.),
        min_height: Val::Percent(100.),
        align_self: if portrait {
            AlignSelf::Center
        } else {
            AlignSelf::FlexStart
        },
        margin: UiRect::left(Val::Px(if portrait { 0. } else { w * 0.045 })),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        row_gap: Val::Px(gap),
        flex_shrink: 0.,
        ..default()
    })
    .with_children(|col| {
        if app.show_settings {
            return settings(col, app, art);
        }
        if !short {
            label(col, "M E L O D I U M    H O U S E", &art.body, 12., GOLD);
            label(col, "FANTASY", &art.serif, (sidebar * 0.18).min(76.), IVORY);
            row(col, |r| {
                line(r, 22., GOLD);
                label(
                    r,
                    "C A R D   G A M E",
                    &art.serif,
                    (sidebar * 0.048).min(20.),
                    GOLD,
                );
                line(r, 22., GOLD);
            });
        } else {
            label(col, "Fantasy Card Game", &art.serif, 24., GOLD);
        }
        label(
            col,
            format!(
                "Level {}    ·    {} / {} XP    ·    {} cards in deck",
                progress.level,
                progress.xp_in_level,
                xp_for_level(progress.level),
                app.profile.active_deck.len()
            ),
            &art.body,
            if short { 12. } else { 14. },
            SEA,
        );
        row(col, |r| {
            choice(r, "Campaign", UiAction::OpenCampaign, 58., true, short, art);
            choice(
                r,
                "LAN & Trade",
                UiAction::OpenLanLobby,
                40.,
                false,
                short,
                art,
            );
        });
        row(col, |r| {
            label(
                r,
                "QUICK DUEL",
                &art.body,
                if short { 11. } else { 12. },
                GOLD,
            );
            for (name, diff) in [
                ("Easy", Difficulty::Easy),
                ("Normal", Difficulty::Normal),
                ("Hard", Difficulty::Hard),
            ] {
                choice(r, name, UiAction::StartMatch(diff), 23., false, short, art);
            }
        });
        row(col, |r| {
            choice(
                r,
                "Collection & Decks",
                UiAction::OpenCollection,
                48.,
                false,
                short,
                art,
            );
            choice(
                r,
                &format!("Packs · {}", pending),
                UiAction::OpenBoosters,
                25.,
                false,
                short,
                art,
            );
            choice(r, "Quests", UiAction::OpenQuests, 23., false, short, art);
        });
        if !short {
            label(
                col,
                format!(
                    "Next pack   {:02}:{:02} / 30:00     ·     {} quest XP ready",
                    seconds / 60,
                    seconds % 60,
                    app.profile.quests.pending_xp
                ),
                &art.body,
                13.,
                IVORY,
            );
            line(col, 100., Color::srgba(0.86, 0.74, 0.45, 0.66));
        }
        row(col, |r| {
            for (name, act, width) in [
                ("How to play", UiAction::OpenTutorial, 31.),
                ("Settings", UiAction::ToggleSettings, 25.),
                ("Credits", UiAction::OpenCredits, 22.),
                ("Quit", UiAction::QuitApp, 16.),
            ] {
                choice(r, name, act, width, false, true, art);
            }
        });
        if let Some(error) = app.save_error.as_ref() {
            label(col, error, &art.body, 14., Color::srgb(1., 0.65, 0.55));
        } else if !short {
            label(
                col,
                format!(
                    "v{}   ·   {}",
                    app.lan.local_version.game_semver, app.credits.studio_line
                ),
                &art.body,
                12.,
                Color::srgb(0.76, 0.82, 0.84),
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn city_covers_the_viewport_and_table_edges_stay_visible() {
        for (w, h) in [(320., 700.), (800., 360.), (1280., 800.), (2560., 1080.)] {
            let (x, y, sw, sh) = bounds(w, h, false);
            assert!(x <= 0. && y <= 0. && x + sw >= w && y + sh >= h);
            assert_eq!(bounds(w, h, true), (0., 0., w, h));
        }
    }

    #[test]
    fn scrolling_and_rotating_a_crowded_board_suppresses_clipped_shadows() {
        let mut game = App::new();
        game.add_systems(Last, sync_visible_shadows);
        let card = game
            .world_mut()
            .spawn((
                GlobalTransform::from_translation(Vec3::new(170., 840., 0.)),
                ShadowStyle(BoxShadow {
                    color: SEA,
                    ..default()
                }),
                CalculatedClip {
                    clip: Rect::new(0., 0., 360., 680.),
                },
            ))
            .id();
        let color = |game: &App| game.world().get::<BoxShadow>(card).unwrap().color;
        game.update();
        assert_eq!(color(&game), Color::NONE);
        // The glow can change while offscreen. Scrolling must restore it.
        game.world_mut()
            .get_mut::<ShadowStyle>(card)
            .unwrap()
            .0
            .color = GOLD;
        game.world_mut()
            .entity_mut(card)
            .insert(GlobalTransform::from_translation(Vec3::new(170., 500., 0.)));
        game.update();
        assert_eq!(color(&game), GOLD);
        game.world_mut().entity_mut(card).insert(CalculatedClip {
            clip: Rect::new(0., 0., 800., 270.),
        });
        game.update();
        assert_eq!(color(&game), Color::NONE);
        game.world_mut().entity_mut(card).remove::<CalculatedClip>();
        game.update();
        assert_eq!(color(&game), GOLD);
        game.world_mut().entity_mut(card).insert(CalculatedClip {
            clip: Rect::new(170., 500., 170., 500.),
        });
        game.update();
        assert_eq!(color(&game), Color::NONE);
        game.world_mut()
            .entity_mut(card)
            .remove::<CalculatedClip>()
            .insert(GlobalTransform::from_scale(Vec3::ZERO));
        game.update();
        assert_eq!(color(&game), Color::NONE);
    }
}
