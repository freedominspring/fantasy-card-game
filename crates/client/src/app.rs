//! Fantasy Card Game — Bevy 0.15 + gilrs Cross-Platform Graphical Client.
//!
//! By Melodium House (https://MelodiumHouse.com) — MIT License.
//! Supports Touch, Mouse & Keyboard, Xbox/Android Gamepad (gilrs), and Android TV Remote
//! across Portrait Phone, Landscape Phone, Android TV, and Desktop layouts.

use crate::anim::{event_to_animation, ActiveAnimation};
use crate::audio::{event_to_sfx, AudioSettings, SfxBank};
use crate::credits::{open_credits_url, CreditsData};
use crate::input::{
    GamepadButton as FcgGamepadButton, InputMode, InputRouter, RawGamepadEvent, SemanticUiAction,
};
use crate::layout::{DeviceFormFactor, LayoutProfile, LayoutSpec};
use crate::screens::{AppScreen, MainMenuButton, VictoryButton, VictoryScreenState};
use bevy::audio::{AudioPlayer, AudioSource, PlaybackSettings, Volume};
use bevy::prelude::*;
use bevy::window::WindowResized;
use fcg_ai::{choose_action, Difficulty, MctsConfig};
use fcg_core::card::{CardDatabase, CardType, Faction};
use fcg_core::rng::GameRng;
use fcg_core::state::{Action, GameState, PlayerId};
use fcg_core::stats::{MatchOutcome, MatchStats, ProgressionSnapshot};
use fcg_core::ux::GameEvent;
use fcg_progression::collection::DeviceCollection;
use fcg_progression::starter::generate_starter_deck;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

pub fn run_app(form_factor: DeviceFormFactor, win_size: Option<(f32, f32)>) {
    let (win_w, win_h) = win_size.unwrap_or(match form_factor {
        DeviceFormFactor::Handheld => (1080.0, 2400.0),
        DeviceFormFactor::AndroidTv => (1280.0, 720.0),
        DeviceFormFactor::DesktopWindow => (1280.0, 800.0),
    });

    let window = if let Some((w, h)) = win_size {
        Window {
            title: "Fantasy Card Game — By Melodium House".into(),
            resolution: (w, h).into(),
            ..default()
        }
    } else {
        Window {
            title: "Fantasy Card Game — By Melodium House".into(),
            ..default()
        }
    };

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(window),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.08, 0.09, 0.13)))
        .insert_resource(GameAppState::new(form_factor, win_w as u32, win_h as u32))
        .add_systems(Startup, setup_scene)
        .add_systems(
            Update,
            (
                handle_window_resize,
                handle_keyboard_and_gamepad_input,
                handle_ui_button_clicks,
                step_ai_and_events,
                rebuild_ui_when_dirty,
            )
                .chain(),
        )
        .run();
}

/// Pure headless smoke test verifying all client subsystems without requiring a GPU/window.
pub fn run_headless_smoke_test() {
    let db = CardDatabase::from_json(include_str!("../../../data/cards.json"))
        .expect("cards.json must load");
    let credits = CreditsData::load_default();
    let bank = SfxBank::load_default();

    // Generate two fresh-install starter decks and run a fast AI match
    let mut col0 = DeviceCollection::new("smoke-p0");
    let mut col1 = DeviceCollection::new("smoke-p1");
    let d0 = generate_starter_deck(&db, &mut col0, "base-01", 2026).expect("starter 0");
    let d1 = generate_starter_deck(&db, &mut col1, "base-01", 2027).expect("starter 1");
    let mut state = GameState::new(&db, d0.card_ids, d1.card_ids, 42).expect("match init");
    let mut rng = GameRng::new(99);
    let cfg = MctsConfig::for_difficulty(Difficulty::Easy);
    while !state.is_over() && state.log.len() < 400 {
        let act = choose_action(&db, &state, cfg, &mut rng);
        state.apply_action(&db, act).expect("legal action");
    }

    let stats = MatchStats::compute(
        &db,
        &state,
        PlayerId::P0,
        95,
        ProgressionSnapshot::default(),
    );

    // Verify all 3 layouts + procedural SFX synthesis
    let l_port = LayoutSpec::compute(1080, 2400, DeviceFormFactor::Handheld);
    let l_land = LayoutSpec::compute(2400, 1080, DeviceFormFactor::Handheld);
    let l_tv = LayoutSpec::compute(1920, 1080, DeviceFormFactor::AndroidTv);
    assert_eq!(l_port.profile, LayoutProfile::PortraitPhone);
    assert_eq!(l_land.profile, LayoutProfile::LandscapePhone);
    assert_eq!(l_tv.profile, LayoutProfile::AndroidTv);

    let wav = bank
        .synthesize_wav("victory_fanfare")
        .expect("victory fanfare wav");
    assert!(wav.len() > 1000);

    println!(
        "SMOKE TEST OK: {} cards | Credits: {} ({}) | Match: {:?} in {} turns (dmg={}) | Layouts: {:?}/{:?}/{:?} | Fanfare WAV: {} bytes",
        db.len(),
        credits.studio_line,
        credits.website_display,
        stats.outcome,
        stats.turns_played,
        stats.damage_dealt,
        l_port.profile,
        l_land.profile,
        l_tv.profile,
        wav.len()
    );
}

#[derive(Resource)]
struct GameAppState {
    db: CardDatabase,
    credits: CreditsData,
    sfx_bank: SfxBank,
    audio_settings: AudioSettings,
    screen: AppScreen,
    form_factor: DeviceFormFactor,
    layout: LayoutSpec,
    input_router: InputRouter,
    menu_focus: usize,
    difficulty: Difficulty,
    match_state: Option<GameState>,
    match_started_at: Option<Instant>,
    ai_rng: GameRng,
    ai_cooldown: f32,
    active_animations: Vec<ActiveAnimation>,
    pending_sfx: Vec<String>,
    victory_state: Option<VictoryScreenState>,
    art_dir: PathBuf,
    art_handles: HashMap<String, Handle<Image>>,
    status_banner: String,
    dirty: bool,
}

impl GameAppState {
    fn new(form_factor: DeviceFormFactor, w: u32, h: u32) -> Self {
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json"))
            .expect("Failed to load cards.json");
        let credits = CreditsData::load_default();
        let sfx_bank = SfxBank::load_default();
        let layout = LayoutSpec::compute(w, h, form_factor);

        // Runtime card art directory (excluded from git); checks local assets/cards first
        let art_dir = std::env::var("FCG_ART_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("assets/cards"));

        Self {
            db,
            credits,
            sfx_bank,
            audio_settings: AudioSettings::default(),
            screen: AppScreen::MainMenu,
            form_factor,
            layout,
            input_router: InputRouter::default(),
            menu_focus: 0,
            difficulty: Difficulty::Normal,
            match_state: None,
            match_started_at: None,
            ai_rng: GameRng::new(2026),
            ai_cooldown: 0.0,
            active_animations: Vec::new(),
            pending_sfx: Vec::new(),
            victory_state: None,
            art_dir,
            art_handles: HashMap::new(),
            status_banner: "Welcome to Fantasy Card Game — By Melodium House".into(),
            dirty: true,
        }
    }

    fn start_match(&mut self, difficulty: Difficulty) {
        self.difficulty = difficulty;
        let seed = self.ai_rng.next_u64();
        let mut col0 = DeviceCollection::new("local-player");
        let mut col1 = DeviceCollection::new("ai-opponent");
        let d0 = generate_starter_deck(&self.db, &mut col0, "base-01", seed)
            .expect("valid player starter deck");
        let d1 = generate_starter_deck(&self.db, &mut col1, "base-01", seed.wrapping_add(1))
            .expect("valid AI starter deck");
        let state =
            GameState::new(&self.db, d0.card_ids, d1.card_ids, seed).expect("valid match state");
        self.match_state = Some(state);
        self.match_started_at = Some(Instant::now());
        self.victory_state = None;
        self.active_animations.clear();
        self.pending_sfx.push("turn_start".into());
        self.screen = AppScreen::Match;
        self.status_banner = format!("Match started vs. {:?} AI!", difficulty);
        self.dirty = true;
    }

    fn finish_match(&mut self) {
        if let Some(state) = &self.match_state {
            let secs = self
                .match_started_at
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(60);
            let won = matches!(
                state.result,
                Some(fcg_core::state::GameResult::Winner(PlayerId::P0))
            );
            let xp = if won { 180 } else { 75 };
            let prog = ProgressionSnapshot {
                xp_earned: xp,
                level_before: 1,
                level_after: if won { 2 } else { 1 },
                xp_in_level: if won { 30 } else { 175 },
                xp_for_next_level: 300,
                booster_timer_secs: (secs + 600).min(1800),
                booster_target_secs: 1800,
            };
            let stats = MatchStats::compute(&self.db, state, PlayerId::P0, secs, prog);
            let end_sfx = match stats.outcome {
                MatchOutcome::Victory => "victory_fanfare",
                MatchOutcome::Defeat => "defeat_sting",
                MatchOutcome::Draw => "draw_chime",
            };
            self.pending_sfx.push(end_sfx.into());
            self.victory_state = Some(VictoryScreenState::new(stats, self.difficulty));
            self.screen = AppScreen::VictorySummary;
            self.dirty = true;
        }
    }

    fn drain_engine_events(&mut self) {
        if let Some(state) = &mut self.match_state {
            let evs = state.drain_events();
            for ev in evs {
                let faction = infer_faction(&self.db, &ev);
                self.active_animations.push(ActiveAnimation {
                    spec: event_to_animation(&ev),
                    elapsed_secs: 0.0,
                });
                self.pending_sfx
                    .push(event_to_sfx(&ev, faction).to_string());
            }
        }
    }
}

fn infer_faction(db: &CardDatabase, ev: &GameEvent) -> Option<Faction> {
    let cid = match ev {
        GameEvent::StackPushed { card_id, .. }
        | GameEvent::StackResolved { card_id, .. }
        | GameEvent::PermanentEnteredPlay { card_id, .. } => Some(card_id.as_str()),
        _ => None,
    }?;
    db.get(cid)?.factions.first().copied()
}

#[derive(Component)]
struct UiRoot;

#[derive(Component, Clone)]
enum UiAction {
    StartMatch(Difficulty),
    OpenCredits,
    OpenCreditsUrl,
    BackToMenu,
    ToggleMute,
    AdjustMaster(f32),
    AdjustSfx(f32),
    AdjustMusic(f32),
    PlayHandCard(usize),
    AttackAll,
    NoBlocks,
    PassPriority,
    Concede,
    CycleLayoutPreview,
    VictoryButton(VictoryButton),
    QuitApp,
}

fn setup_scene(mut commands: Commands) {
    commands.spawn(Camera2d);
}

fn handle_window_resize(mut events: EventReader<WindowResized>, mut app: ResMut<GameAppState>) {
    for ev in events.read() {
        let w = ev.width.max(320.0) as u32;
        let h = ev.height.max(320.0) as u32;
        app.layout = LayoutSpec::compute(w, h, app.form_factor);
        app.dirty = true;
    }
}

fn handle_keyboard_and_gamepad_input(
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    mut app: ResMut<GameAppState>,
    mut exit: EventWriter<AppExit>,
) {
    let mut actions: Vec<SemanticUiAction> = Vec::new();

    // Keyboard -> SemanticAction via InputRouter
    if keys.just_pressed(KeyCode::Space) {
        actions.push(SemanticUiAction::PassPriority);
    }
    if keys.just_pressed(KeyCode::KeyA) {
        actions.push(SemanticUiAction::AttackAll);
    }
    if keys.just_pressed(KeyCode::Enter) {
        actions.push(SemanticUiAction::Select);
    }
    if keys.just_pressed(KeyCode::Escape) {
        actions.push(SemanticUiAction::Back);
    }
    if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::KeyW) {
        actions.push(SemanticUiAction::NavigateUp);
    }
    if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::KeyS) {
        actions.push(SemanticUiAction::NavigateDown);
    }
    if keys.just_pressed(KeyCode::ArrowLeft) {
        actions.push(SemanticUiAction::NavigateLeft);
    }
    if keys.just_pressed(KeyCode::ArrowRight) {
        actions.push(SemanticUiAction::NavigateRight);
    }

    // Xbox / Android Controller (gilrs) -> SemanticAction via InputRouter
    for gp in gamepads.iter() {
        if gp.just_pressed(GamepadButton::South) {
            if let Some(a) = app
                .input_router
                .handle_gamepad(RawGamepadEvent::ButtonPressed(FcgGamepadButton::South))
            {
                actions.push(a);
            }
        }
        if gp.just_pressed(GamepadButton::East) {
            if let Some(a) = app
                .input_router
                .handle_gamepad(RawGamepadEvent::ButtonPressed(FcgGamepadButton::East))
            {
                actions.push(a);
            }
        }
        if gp.just_pressed(GamepadButton::West) {
            if let Some(a) = app
                .input_router
                .handle_gamepad(RawGamepadEvent::ButtonPressed(FcgGamepadButton::West))
            {
                actions.push(a);
            }
        }
        if gp.just_pressed(GamepadButton::North) {
            if let Some(a) = app
                .input_router
                .handle_gamepad(RawGamepadEvent::ButtonPressed(FcgGamepadButton::North))
            {
                actions.push(a);
            }
        }
        if gp.just_pressed(GamepadButton::DPadUp) {
            if let Some(a) = app
                .input_router
                .handle_gamepad(RawGamepadEvent::ButtonPressed(FcgGamepadButton::DpadUp))
            {
                actions.push(a);
            }
        }
        if gp.just_pressed(GamepadButton::DPadDown) {
            if let Some(a) = app
                .input_router
                .handle_gamepad(RawGamepadEvent::ButtonPressed(FcgGamepadButton::DpadDown))
            {
                actions.push(a);
            }
        }
        if gp.just_pressed(GamepadButton::DPadLeft) {
            if let Some(a) = app
                .input_router
                .handle_gamepad(RawGamepadEvent::ButtonPressed(FcgGamepadButton::DpadLeft))
            {
                actions.push(a);
            }
        }
        if gp.just_pressed(GamepadButton::DPadRight) {
            if let Some(a) = app
                .input_router
                .handle_gamepad(RawGamepadEvent::ButtonPressed(FcgGamepadButton::DpadRight))
            {
                actions.push(a);
            }
        }
    }

    for act in actions {
        match app.screen {
            AppScreen::MainMenu => match act {
                SemanticUiAction::NavigateUp => {
                    let len = MainMenuButton::ALL.len();
                    app.menu_focus = (app.menu_focus + len - 1) % len;
                    app.pending_sfx.push("ui_click".into());
                    app.dirty = true;
                }
                SemanticUiAction::NavigateDown => {
                    app.menu_focus = (app.menu_focus + 1) % MainMenuButton::ALL.len();
                    app.pending_sfx.push("ui_click".into());
                    app.dirty = true;
                }
                SemanticUiAction::Select => {
                    app.pending_sfx.push("ui_click".into());
                    match MainMenuButton::ALL[app.menu_focus] {
                        MainMenuButton::PlayEasy => app.start_match(Difficulty::Easy),
                        MainMenuButton::PlayNormal => app.start_match(Difficulty::Normal),
                        MainMenuButton::PlayHard => app.start_match(Difficulty::Hard),
                        MainMenuButton::Credits => {
                            app.screen = AppScreen::Credits;
                            app.dirty = true;
                        }
                        MainMenuButton::ToggleMute => {
                            app.audio_settings.muted = !app.audio_settings.muted;
                            app.dirty = true;
                        }
                        MainMenuButton::Quit => {
                            exit.send(AppExit::Success);
                        }
                    }
                }
                _ => {}
            },
            AppScreen::Credits => {
                if matches!(act, SemanticUiAction::Back) {
                    app.screen = AppScreen::MainMenu;
                    app.dirty = true;
                } else if matches!(act, SemanticUiAction::Select) {
                    let url = app.credits.website_url.clone();
                    open_credits_url(&url, app.form_factor);
                }
            }
            AppScreen::VictorySummary => match act {
                SemanticUiAction::NavigateLeft | SemanticUiAction::NavigateUp => {
                    if let Some(vs) = &mut app.victory_state {
                        vs.move_focus(-1);
                        app.pending_sfx.push("ui_click".into());
                        app.dirty = true;
                    }
                }
                SemanticUiAction::NavigateRight | SemanticUiAction::NavigateDown => {
                    if let Some(vs) = &mut app.victory_state {
                        vs.move_focus(1);
                        app.pending_sfx.push("ui_click".into());
                        app.dirty = true;
                    }
                }
                SemanticUiAction::Select => {
                    if let Some(btn) = app.victory_state.as_ref().map(|v| v.selected_button()) {
                        match btn {
                            VictoryButton::Rematch => {
                                let d = app.difficulty;
                                app.start_match(d);
                            }
                            VictoryButton::ContinueCampaign => {
                                app.start_match(Difficulty::Normal);
                            }
                            VictoryButton::BackToMenu => {
                                app.screen = AppScreen::MainMenu;
                                app.dirty = true;
                            }
                        }
                    }
                }
                SemanticUiAction::Back => {
                    app.screen = AppScreen::MainMenu;
                    app.dirty = true;
                }
                _ => {}
            },
            AppScreen::Match => {
                if matches!(act, SemanticUiAction::PassPriority) {
                    apply_local_player_action(&mut app, Action::PassPriority);
                } else if matches!(act, SemanticUiAction::AttackAll) {
                    apply_local_player_action(&mut app, Action::AttackWithAll);
                } else if matches!(act, SemanticUiAction::Back) {
                    app.screen = AppScreen::MainMenu;
                    app.dirty = true;
                }
            }
        }
    }
}

fn apply_local_player_action(app: &mut GameAppState, desired: Action) {
    let applied = if let Some(state) = &mut app.match_state {
        if state.priority_player == PlayerId::P0 && !state.is_over() {
            state.apply_action(&app.db, desired).is_ok()
        } else {
            false
        }
    } else {
        false
    };
    if applied {
        app.drain_engine_events();
        app.dirty = true;
        if app.match_state.as_ref().is_some_and(|s| s.is_over()) {
            app.finish_match();
        }
    }
}

fn play_hand_card_at(app: &mut GameAppState, hand_idx: usize) {
    let chosen = if let Some(state) = &app.match_state {
        if state.priority_player != PlayerId::P0 || state.is_over() {
            None
        } else {
            state.legal_actions(&app.db).into_iter().find(|a| {
                matches!(
                    a,
                    Action::PlayLand { hand_index }
                        | Action::PlaySoldier { hand_index, .. }
                        | Action::PlayRelic { hand_index, .. }
                        | Action::CastSpell { hand_index, .. }
                        if *hand_index == hand_idx
                )
            })
        }
    } else {
        None
    };

    if let Some(act) = chosen {
        apply_local_player_action(app, act);
    }
}

fn handle_ui_button_clicks(
    mut interactions: Query<(&Interaction, &UiAction), Changed<Interaction>>,
    mut app: ResMut<GameAppState>,
    mut exit: EventWriter<AppExit>,
) {
    for (interaction, action) in &mut interactions {
        if *interaction != Interaction::Pressed {
            continue;
        }
        app.input_router.mode = InputMode::MouseKeyboard;
        app.pending_sfx.push("ui_click".into());
        match action.clone() {
            UiAction::StartMatch(diff) => app.start_match(diff),
            UiAction::OpenCredits => {
                app.screen = AppScreen::Credits;
                app.dirty = true;
            }
            UiAction::OpenCreditsUrl => {
                let url = app.credits.website_url.clone();
                let opened = open_credits_url(&url, app.form_factor);
                if !opened {
                    app.status_banner = format!("Visit {}", app.credits.website_display);
                    app.dirty = true;
                }
            }
            UiAction::BackToMenu => {
                app.screen = AppScreen::MainMenu;
                app.dirty = true;
            }
            UiAction::ToggleMute => {
                app.audio_settings.muted = !app.audio_settings.muted;
                app.dirty = true;
            }
            UiAction::AdjustMaster(d) => {
                app.audio_settings.master_volume =
                    (app.audio_settings.master_volume + d).clamp(0.0, 1.0);
                app.dirty = true;
            }
            UiAction::AdjustSfx(d) => {
                app.audio_settings.sfx_volume = (app.audio_settings.sfx_volume + d).clamp(0.0, 1.0);
                app.dirty = true;
            }
            UiAction::AdjustMusic(d) => {
                app.audio_settings.music_volume =
                    (app.audio_settings.music_volume + d).clamp(0.0, 1.0);
                app.dirty = true;
            }
            UiAction::PlayHandCard(idx) => play_hand_card_at(&mut app, idx),
            UiAction::AttackAll => apply_local_player_action(&mut app, Action::AttackWithAll),
            UiAction::NoBlocks => apply_local_player_action(&mut app, Action::NoBlocks),
            UiAction::PassPriority => apply_local_player_action(&mut app, Action::PassPriority),
            UiAction::Concede => apply_local_player_action(&mut app, Action::Concede),
            UiAction::CycleLayoutPreview => {
                app.form_factor = match app.form_factor {
                    DeviceFormFactor::DesktopWindow => DeviceFormFactor::Handheld,
                    DeviceFormFactor::Handheld => DeviceFormFactor::AndroidTv,
                    DeviceFormFactor::AndroidTv => DeviceFormFactor::DesktopWindow,
                };
                let (w, h) = match app.form_factor {
                    DeviceFormFactor::Handheld => (1080, 2400),
                    DeviceFormFactor::AndroidTv => (1920, 1080),
                    DeviceFormFactor::DesktopWindow => (1280, 800),
                };
                app.layout = LayoutSpec::compute(w, h, app.form_factor);
                app.dirty = true;
            }
            UiAction::VictoryButton(btn) => match btn {
                VictoryButton::Rematch => {
                    let d = app.difficulty;
                    app.start_match(d);
                }
                VictoryButton::ContinueCampaign => app.start_match(Difficulty::Normal),
                VictoryButton::BackToMenu => {
                    app.screen = AppScreen::MainMenu;
                    app.dirty = true;
                }
            },
            UiAction::QuitApp => {
                exit.send(AppExit::Success);
            }
        }
    }
}

fn step_ai_and_events(
    time: Res<Time>,
    mut commands: Commands,
    mut audio_assets: ResMut<Assets<AudioSource>>,
    mut app: ResMut<GameAppState>,
) {
    let dt = time.delta_secs();

    // Tick active animations
    let before_anim = app.active_animations.len();
    for a in &mut app.active_animations {
        a.elapsed_secs += dt;
    }
    app.active_animations.retain(|a| !a.is_done());
    if app.active_animations.len() != before_anim {
        app.dirty = true;
    }

    if let Some(vs) = &mut app.victory_state {
        vs.celebration_elapsed_secs += dt;
    }

    // Play pending procedural SFX through Bevy Audio
    let gain = app.audio_settings.effective_sfx_gain();
    let pending: Vec<String> = std::mem::take(&mut app.pending_sfx);
    if gain > 0.001 {
        for key in pending.into_iter().take(4) {
            if let Some(wav) = app.sfx_bank.synthesize_wav(&key) {
                let handle = audio_assets.add(AudioSource { bytes: wav.into() });
                commands.spawn((
                    AudioPlayer::new(handle),
                    PlaybackSettings::DESPAWN.with_volume(Volume::new(gain)),
                ));
            }
        }
    }

    // Step AI when it's P1's priority during a match
    if app.screen == AppScreen::Match {
        app.ai_cooldown -= dt;
        if app.ai_cooldown <= 0.0 {
            let needs_ai = app
                .match_state
                .as_ref()
                .is_some_and(|s| !s.is_over() && s.priority_player == PlayerId::P1);
            if needs_ai {
                let cfg = match app.difficulty {
                    Difficulty::Easy => MctsConfig::for_difficulty(Difficulty::Easy),
                    Difficulty::Normal => MctsConfig::deterministic(Difficulty::Normal, 25, 6),
                    Difficulty::Hard => MctsConfig::deterministic(Difficulty::Hard, 60, 8),
                };
                let app_ref = &mut *app;
                let act = {
                    let st = app_ref.match_state.as_ref().unwrap();
                    choose_action(&app_ref.db, st, cfg, &mut app_ref.ai_rng)
                };
                if let Some(st) = &mut app_ref.match_state {
                    let _ = st.apply_action(&app_ref.db, act);
                }
                app.drain_engine_events();
                app.ai_cooldown = 0.25;
                app.dirty = true;
                if app.match_state.as_ref().is_some_and(|s| s.is_over()) {
                    app.finish_match();
                }
            }
        }
    }
}

fn faction_color(f: Option<Faction>) -> Color {
    match f {
        Some(Faction::Verdant) => Color::srgb(0.18, 0.45, 0.24),
        Some(Faction::Frost) => Color::srgb(0.18, 0.36, 0.56),
        Some(Faction::Shadow) => Color::srgb(0.32, 0.18, 0.42),
        Some(Faction::Ember) => Color::srgb(0.56, 0.20, 0.16),
        Some(Faction::Dawn) => Color::srgb(0.58, 0.48, 0.20),
        _ => Color::srgb(0.30, 0.32, 0.36),
    }
}

fn try_load_card_art(
    app: &mut GameAppState,
    asset_server: &AssetServer,
    card_id: &str,
) -> Option<Handle<Image>> {
    if let Some(h) = app.art_handles.get(card_id) {
        return Some(h.clone());
    }
    if let Ok(entries) = std::fs::read_dir(&app.art_dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with(card_id) && (name.ends_with(".webp") || name.ends_with(".png")) {
                let rel = format!("cards/{}", name);
                let h: Handle<Image> = asset_server.load(rel);
                app.art_handles.insert(card_id.to_string(), h.clone());
                return Some(h);
            }
        }
    }
    None
}

fn spawn_btn(parent: &mut ChildBuilder, label: &str, action: UiAction, bg: Color, focused: bool) {
    let border = if focused {
        Color::srgb(1.0, 0.85, 0.35)
    } else {
        Color::srgb(0.45, 0.48, 0.58)
    };
    parent
        .spawn((
            Button,
            action,
            Node {
                padding: UiRect::axes(Val::Px(14.0), Val::Px(9.0)),
                margin: UiRect::all(Val::Px(4.0)),
                border: UiRect::all(Val::Px(if focused { 3.0 } else { 1.5 })),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(bg),
            BorderColor(border),
        ))
        .with_children(|b| {
            b.spawn((
                Text::new(label),
                TextFont {
                    font_size: 16.0,
                    ..default()
                },
                TextColor(Color::WHITE),
            ));
        });
}

fn rebuild_ui_when_dirty(
    mut commands: Commands,
    existing: Query<Entity, With<UiRoot>>,
    asset_server: Res<AssetServer>,
    mut app: ResMut<GameAppState>,
) {
    if !app.dirty {
        return;
    }
    app.dirty = false;

    for e in &existing {
        commands.entity(e).despawn_recursive();
    }

    let safe_pad = Val::Px((app.layout.safe_margin_ratio * app.layout.viewport_w as f32).max(12.0));

    match app.screen {
        AppScreen::MainMenu => {
            let focus = app.menu_focus;
            let audio = app.audio_settings;
            let profile = app.layout.profile;
            commands
                .spawn((
                    UiRoot,
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        padding: UiRect::all(safe_pad),
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(10.0),
                        ..default()
                    },
                ))
                .with_children(|root| {
                    root.spawn((
                        Text::new("FANTASY CARD GAME"),
                        TextFont {
                            font_size: 38.0,
                            ..default()
                        },
                        TextColor(Color::srgb(0.98, 0.86, 0.45)),
                    ));
                    root.spawn((
                        Text::new(format!(
                            "By Melodium House  •  v{}  •  Layout: {:?}",
                            env!("CARGO_PKG_VERSION"),
                            profile
                        )),
                        TextFont {
                            font_size: 16.0,
                            ..default()
                        },
                        TextColor(Color::srgb(0.78, 0.82, 0.9)),
                    ));

                    spawn_btn(
                        root,
                        "Play vs. Easy AI",
                        UiAction::StartMatch(Difficulty::Easy),
                        Color::srgb(0.20, 0.46, 0.28),
                        focus == 0,
                    );
                    spawn_btn(
                        root,
                        "Play vs. Normal AI (MCTS)",
                        UiAction::StartMatch(Difficulty::Normal),
                        Color::srgb(0.20, 0.36, 0.56),
                        focus == 1,
                    );
                    spawn_btn(
                        root,
                        "Play vs. Hard AI (Deep MCTS)",
                        UiAction::StartMatch(Difficulty::Hard),
                        Color::srgb(0.54, 0.22, 0.20),
                        focus == 2,
                    );
                    spawn_btn(
                        root,
                        "Credits (Melodium House & Licenses)",
                        UiAction::OpenCredits,
                        Color::srgb(0.32, 0.26, 0.44),
                        focus == 3,
                    );

                    // Audio sliders (Master, SFX, Music) + Mute
                    root.spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            flex_wrap: FlexWrap::Wrap,
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            margin: UiRect::top(Val::Px(12.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.14, 0.16, 0.22, 0.9)),
                    ))
                    .with_children(|bar| {
                        spawn_btn(
                            bar,
                            if audio.muted { "Audio: MUTED" } else { "Audio: ON" },
                            UiAction::ToggleMute,
                            Color::srgb(0.26, 0.28, 0.36),
                            focus == 4,
                        );
                        spawn_btn(bar, "Master -", UiAction::AdjustMaster(-0.1), Color::srgb(0.22, 0.24, 0.30), false);
                        bar.spawn((
                            Text::new(format!("M:{:.0}%", audio.master_volume * 100.0)),
                            TextFont { font_size: 14.0, ..default() },
                            TextColor(Color::WHITE),
                        ));
                        spawn_btn(bar, "Master +", UiAction::AdjustMaster(0.1), Color::srgb(0.22, 0.24, 0.30), false);

                        spawn_btn(bar, "SFX -", UiAction::AdjustSfx(-0.1), Color::srgb(0.22, 0.24, 0.30), false);
                        bar.spawn((
                            Text::new(format!("SFX:{:.0}%", audio.sfx_volume * 100.0)),
                            TextFont { font_size: 14.0, ..default() },
                            TextColor(Color::WHITE),
                        ));
                        spawn_btn(bar, "SFX +", UiAction::AdjustSfx(0.1), Color::srgb(0.22, 0.24, 0.30), false);

                        spawn_btn(bar, "Music -", UiAction::AdjustMusic(-0.1), Color::srgb(0.22, 0.24, 0.30), false);
                        bar.spawn((
                            Text::new(format!("Mus:{:.0}%", audio.music_volume * 100.0)),
                            TextFont { font_size: 14.0, ..default() },
                            TextColor(Color::WHITE),
                        ));
                        spawn_btn(bar, "Music +", UiAction::AdjustMusic(0.1), Color::srgb(0.22, 0.24, 0.30), false);
                    });

                    spawn_btn(
                        root,
                        "Quit",
                        UiAction::QuitApp,
                        Color::srgb(0.30, 0.20, 0.22),
                        focus == 5,
                    );
                    root.spawn((
                        Text::new("Controls: Touch / Mouse / Keyboard (Arrows+Enter, Space=Pass, A=Attack All) / Xbox Controller & TV Remote"),
                        TextFont { font_size: 13.0, ..default() },
                        TextColor(Color::srgb(0.65, 0.68, 0.76)),
                    ));
                });
        }

        AppScreen::Credits => {
            let credits = app.credits.clone();
            let is_tv = app.form_factor == DeviceFormFactor::AndroidTv;
            commands
                .spawn((
                    UiRoot,
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        padding: UiRect::all(safe_pad),
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::FlexStart,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(8.0),
                        overflow: Overflow::clip_y(),
                        ..default()
                    },
                ))
                .with_children(|root| {
                    root.spawn((
                        Text::new("CREDITS"),
                        TextFont {
                            font_size: 32.0,
                            ..default()
                        },
                        TextColor(Color::srgb(0.98, 0.86, 0.45)),
                    ));
                    root.spawn((
                        Text::new(credits.studio_line.clone()),
                        TextFont {
                            font_size: 24.0,
                            ..default()
                        },
                        TextColor(Color::WHITE),
                    ));
                    if is_tv {
                        root.spawn((
                            Text::new(credits.website_display.clone()),
                            TextFont {
                                font_size: 20.0,
                                ..default()
                            },
                            TextColor(Color::srgb(0.55, 0.82, 1.0)),
                        ));
                    } else {
                        spawn_btn(
                            root,
                            &format!("{} (Open in Browser)", credits.website_display),
                            UiAction::OpenCreditsUrl,
                            Color::srgb(0.18, 0.36, 0.56),
                            true,
                        );
                    }
                    root.spawn((
                        Text::new(credits.license_line.clone()),
                        TextFont {
                            font_size: 16.0,
                            ..default()
                        },
                        TextColor(Color::srgb(0.85, 0.88, 0.72)),
                    ));

                    for sec in &credits.sections {
                        root.spawn((
                            Text::new(format!("— {} —", sec.heading)),
                            TextFont {
                                font_size: 17.0,
                                ..default()
                            },
                            TextColor(Color::srgb(0.95, 0.82, 0.45)),
                        ));
                        for entry in &sec.entries {
                            root.spawn((
                                Text::new(format!("{} — {}", entry.name, entry.role)),
                                TextFont {
                                    font_size: 14.0,
                                    ..default()
                                },
                                TextColor(Color::srgb(0.82, 0.84, 0.90)),
                            ));
                        }
                    }

                    spawn_btn(
                        root,
                        "Back to Menu",
                        UiAction::BackToMenu,
                        Color::srgb(0.28, 0.30, 0.38),
                        false,
                    );
                });
        }

        AppScreen::VictorySummary => {
            if let Some(vs) = app.victory_state.clone() {
                let s = &vs.stats;
                let (title, title_color) = match s.outcome {
                    MatchOutcome::Victory => ("VICTORY!", Color::srgb(1.0, 0.86, 0.30)),
                    MatchOutcome::Defeat => ("DEFEAT", Color::srgb(0.95, 0.32, 0.28)),
                    MatchOutcome::Draw => ("DRAW", Color::srgb(0.75, 0.82, 0.95)),
                };
                let life_line: String = s
                    .life_graph
                    .iter()
                    .take(10)
                    .map(|pt| format!("T{}:{}/{}", pt.turn, pt.my_life, pt.opp_life))
                    .collect::<Vec<_>>()
                    .join("  ");
                let mvp_line = s
                    .mvp_card
                    .as_ref()
                    .map(|m| format!("{} (#{}, {} dmg)", m.name, m.card_id, m.damage_dealt))
                    .unwrap_or_else(|| "None".into());
                let lands = *s.cards_played_by_type.get(&CardType::Land).unwrap_or(&0);
                let soldiers = *s.cards_played_by_type.get(&CardType::Soldier).unwrap_or(&0);
                let spells = *s.cards_played_by_type.get(&CardType::Spell).unwrap_or(&0);
                let relics = *s.cards_played_by_type.get(&CardType::Relic).unwrap_or(&0);
                let xp_pct = if s.xp_for_next_level == 0 {
                    100.0
                } else {
                    (s.xp_in_level as f32 / s.xp_for_next_level as f32 * 100.0).clamp(0.0, 100.0)
                };

                commands
                    .spawn((
                        UiRoot,
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Percent(100.0),
                            padding: UiRect::all(safe_pad),
                            flex_direction: FlexDirection::Column,
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            row_gap: Val::Px(6.0),
                            ..default()
                        },
                    ))
                    .with_children(|root| {
                        root.spawn((
                            Text::new(title),
                            TextFont { font_size: 42.0, ..default() },
                            TextColor(title_color),
                        ));
                        root.spawn((
                            Text::new(format!(
                                "Duration: {}s  •  Turns: {} (Rounds: {})  •  Damage Dealt: {}  •  Damage Taken: {}",
                                s.duration_secs, s.turns_played, s.rounds_played, s.damage_dealt, s.damage_taken
                            )),
                            TextFont { font_size: 15.0, ..default() },
                            TextColor(Color::WHITE),
                        ));
                        root.spawn((
                            Text::new(format!(
                                "Cards Played — Lands: {}  Soldiers: {}  Spells: {}  Relics: {}  |  Soldiers Destroyed/Lost: {}/{}",
                                lands, soldiers, spells, relics, s.soldiers_destroyed, s.soldiers_lost
                            )),
                            TextFont { font_size: 15.0, ..default() },
                            TextColor(Color::srgb(0.85, 0.88, 0.94)),
                        ));
                        root.spawn((
                            Text::new(format!(
                                "Spells Cast: {}  •  Crystal Stored/Spent: {}/{}  •  Largest Hit: {}  •  MVP: {}",
                                s.spells_cast, s.crystals_stored, s.crystals_spent, s.largest_hit, mvp_line
                            )),
                            TextFont { font_size: 15.0, ..default() },
                            TextColor(Color::srgb(0.95, 0.88, 0.65)),
                        ));
                        root.spawn((
                            Text::new(format!("Life Graph (You/Opp): {}", life_line)),
                            TextFont { font_size: 13.0, ..default() },
                            TextColor(Color::srgb(0.65, 0.88, 0.98)),
                        ));
                        root.spawn((
                            Text::new(format!(
                                "XP Earned: +{}  (Lv {} -> Lv {}{}, {:.0}% to next)  |  Booster Timer: {}/{}s ({:.0}%)",
                                s.xp_earned,
                                s.level_before,
                                s.level_after,
                                if s.leveled_up { " LEVEL UP!" } else { "" },
                                xp_pct,
                                s.booster_timer_secs,
                                s.booster_target_secs,
                                s.booster_progress_pct
                            )),
                            TextFont { font_size: 15.0, ..default() },
                            TextColor(Color::srgb(0.55, 0.96, 0.65)),
                        ));

                        root.spawn(Node {
                            flex_direction: FlexDirection::Row,
                            margin: UiRect::top(Val::Px(14.0)),
                            ..default()
                        })
                        .with_children(|row| {
                            spawn_btn(
                                row,
                                "Rematch",
                                UiAction::VictoryButton(VictoryButton::Rematch),
                                Color::srgb(0.20, 0.48, 0.28),
                                vs.selected_button() == VictoryButton::Rematch,
                            );
                            spawn_btn(
                                row,
                                "Continue Campaign",
                                UiAction::VictoryButton(VictoryButton::ContinueCampaign),
                                Color::srgb(0.20, 0.36, 0.56),
                                vs.selected_button() == VictoryButton::ContinueCampaign,
                            );
                            spawn_btn(
                                row,
                                "Back to Menu",
                                UiAction::VictoryButton(VictoryButton::BackToMenu),
                                Color::srgb(0.32, 0.30, 0.38),
                                vs.selected_button() == VictoryButton::BackToMenu,
                            );
                        });
                    });
            }
        }

        AppScreen::Match => {
            if let Some(state) = app.match_state.clone() {
                let playable = state.playable_hand_indices(&app.db, PlayerId::P0);
                let legal_atk = state.legal_attackers(&app.db, PlayerId::P0);
                let anim_text = app
                    .active_animations
                    .last()
                    .map(|a| a.spec.label.clone())
                    .unwrap_or_else(|| app.status_banner.clone());
                let profile = app.layout.profile;
                let hand_ids = state.players[0].hand.clone();
                let mut hand_art: Vec<Option<Handle<Image>>> = Vec::with_capacity(hand_ids.len());
                for cid in &hand_ids {
                    hand_art.push(try_load_card_art(&mut app, &asset_server, cid));
                }

                let p0 = &state.players[0];
                let p1 = &state.players[1];

                commands
                    .spawn((
                        UiRoot,
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Percent(100.0),
                            padding: UiRect::all(safe_pad),
                            flex_direction: FlexDirection::Column,
                            justify_content: JustifyContent::SpaceBetween,
                            row_gap: Val::Px(6.0),
                            ..default()
                        },
                    ))
                    .with_children(|root| {
                        // Opponent HUD
                        root.spawn((
                            Node {
                                width: Val::Percent(100.0),
                                padding: UiRect::all(Val::Px(8.0)),
                                justify_content: JustifyContent::SpaceBetween,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.16, 0.13, 0.19)),
                        ))
                        .with_children(|hud| {
                            hud.spawn((
                                Text::new(format!(
                                    "AI ({:?}) | Life: {} | Hand: {} | Deck: {} | Crystal: {}",
                                    app.difficulty,
                                    p1.life,
                                    p1.hand.len(),
                                    p1.deck.len(),
                                    p1.crystals
                                )),
                                TextFont {
                                    font_size: 16.0,
                                    ..default()
                                },
                                TextColor(Color::srgb(1.0, 0.78, 0.75)),
                            ));
                            hud.spawn((
                                Text::new(format!(
                                    "Round {} • {:?} • {:?} • Layout: {:?}",
                                    state.round, state.phase, state.time_of_day, profile
                                )),
                                TextFont {
                                    font_size: 14.0,
                                    ..default()
                                },
                                TextColor(Color::srgb(0.82, 0.86, 0.94)),
                            ));
                        });

                        // Opponent Battlefield
                        root.spawn((
                            Node {
                                width: Val::Percent(100.0),
                                min_height: Val::Px(86.0),
                                flex_direction: FlexDirection::Row,
                                flex_wrap: FlexWrap::Wrap,
                                align_items: AlignItems::Center,
                                padding: UiRect::all(Val::Px(6.0)),
                                column_gap: Val::Px(6.0),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.13, 0.12, 0.16, 0.85)),
                        ))
                        .with_children(|row| {
                            for perm in state
                                .permanents
                                .iter()
                                .filter(|p| p.controller == PlayerId::P1)
                            {
                                let (a, h) = state.effective_stats(&app.db, perm.id);
                                let tag = if perm.card_type == CardType::Soldier {
                                    format!("{} {}/{}", perm.name, a, h - perm.damage)
                                } else {
                                    perm.name.clone()
                                };
                                row.spawn((
                                    Node {
                                        padding: UiRect::all(Val::Px(6.0)),
                                        border: UiRect::all(Val::Px(1.5)),
                                        ..default()
                                    },
                                    BackgroundColor(faction_color(perm.factions.first().copied())),
                                    BorderColor(if perm.tapped {
                                        Color::srgb(0.4, 0.4, 0.4)
                                    } else {
                                        Color::srgb(0.85, 0.85, 0.9)
                                    }),
                                ))
                                .with_children(|card| {
                                    card.spawn((
                                        Text::new(if perm.tapped {
                                            format!("{} [T]", tag)
                                        } else {
                                            tag
                                        }),
                                        TextFont {
                                            font_size: 13.0,
                                            ..default()
                                        },
                                        TextColor(Color::WHITE),
                                    ));
                                });
                            }
                        });
                        // Animation / Event Banner
                        root.spawn((
                            Node {
                                width: Val::Percent(100.0),
                                padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                                justify_content: JustifyContent::Center,
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.22, 0.24, 0.34, 0.9)),
                        ))
                        .with_children(|bar| {
                            bar.spawn((
                                Text::new(format!(
                                    "Priority: {:?}  •  Stack: {}  •  {}",
                                    state.priority_player,
                                    state.stack.len(),
                                    anim_text
                                )),
                                TextFont {
                                    font_size: 14.0,
                                    ..default()
                                },
                                TextColor(Color::srgb(1.0, 0.92, 0.55)),
                            ));
                        });

                        // Player Battlefield
                        root.spawn((
                            Node {
                                width: Val::Percent(100.0),
                                min_height: Val::Px(86.0),
                                flex_direction: FlexDirection::Row,
                                flex_wrap: FlexWrap::Wrap,
                                align_items: AlignItems::Center,
                                padding: UiRect::all(Val::Px(6.0)),
                                column_gap: Val::Px(6.0),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.11, 0.16, 0.18, 0.85)),
                        ))
                        .with_children(|row| {
                            for perm in state
                                .permanents
                                .iter()
                                .filter(|p| p.controller == PlayerId::P0)
                            {
                                let (a, h) = state.effective_stats(&app.db, perm.id);
                                let can_atk = legal_atk.contains(&perm.id);
                                let tag = if perm.card_type == CardType::Soldier {
                                    format!("{} {}/{}", perm.name, a, h - perm.damage)
                                } else {
                                    perm.name.clone()
                                };
                                row.spawn((
                                    Node {
                                        padding: UiRect::all(Val::Px(6.0)),
                                        border: UiRect::all(Val::Px(if can_atk {
                                            2.5
                                        } else {
                                            1.5
                                        })),
                                        ..default()
                                    },
                                    BackgroundColor(faction_color(perm.factions.first().copied())),
                                    BorderColor(if can_atk {
                                        Color::srgb(1.0, 0.85, 0.25)
                                    } else if perm.tapped {
                                        Color::srgb(0.4, 0.4, 0.4)
                                    } else {
                                        Color::srgb(0.85, 0.9, 0.95)
                                    }),
                                ))
                                .with_children(|card| {
                                    card.spawn((
                                        Text::new(if perm.tapped {
                                            format!("{} [T]", tag)
                                        } else {
                                            tag
                                        }),
                                        TextFont {
                                            font_size: 13.0,
                                            ..default()
                                        },
                                        TextColor(Color::WHITE),
                                    ));
                                });
                            }
                        });

                        // Action Bar + Player HUD
                        root.spawn((
                            Node {
                                width: Val::Percent(100.0),
                                flex_direction: FlexDirection::Row,
                                flex_wrap: FlexWrap::Wrap,
                                justify_content: JustifyContent::SpaceBetween,
                                align_items: AlignItems::Center,
                                padding: UiRect::all(Val::Px(6.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.13, 0.17, 0.22)),
                        ))
                        .with_children(|hud| {
                            hud.spawn((
                                Text::new(format!(
                                    "YOU | Life: {} | Deck: {} | Crystal: {}",
                                    p0.life,
                                    p0.deck.len(),
                                    p0.crystals
                                )),
                                TextFont {
                                    font_size: 16.0,
                                    ..default()
                                },
                                TextColor(Color::srgb(0.65, 0.96, 0.72)),
                            ));
                            hud.spawn(Node {
                                flex_direction: FlexDirection::Row,
                                flex_wrap: FlexWrap::Wrap,
                                ..default()
                            })
                            .with_children(|btns| {
                                spawn_btn(
                                    btns,
                                    "Pass [Space]",
                                    UiAction::PassPriority,
                                    Color::srgb(0.22, 0.36, 0.54),
                                    false,
                                );
                                spawn_btn(
                                    btns,
                                    "Attack All [A]",
                                    UiAction::AttackAll,
                                    Color::srgb(0.58, 0.24, 0.18),
                                    false,
                                );
                                spawn_btn(
                                    btns,
                                    "No Blocks",
                                    UiAction::NoBlocks,
                                    Color::srgb(0.32, 0.30, 0.40),
                                    false,
                                );
                                spawn_btn(
                                    btns,
                                    "Layout",
                                    UiAction::CycleLayoutPreview,
                                    Color::srgb(0.24, 0.30, 0.34),
                                    false,
                                );
                                spawn_btn(
                                    btns,
                                    "Concede",
                                    UiAction::Concede,
                                    Color::srgb(0.42, 0.18, 0.20),
                                    false,
                                );
                            });
                        });

                        // Player Hand (with runtime card art images or styled placeholders)
                        root.spawn((
                            Node {
                                width: Val::Percent(100.0),
                                min_height: Val::Px(130.0),
                                flex_direction: FlexDirection::Row,
                                flex_wrap: FlexWrap::Wrap,
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::FlexEnd,
                                column_gap: Val::Px(6.0),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.10, 0.11, 0.15, 0.92)),
                        ))
                        .with_children(|hand| {
                            for (idx, cid) in hand_ids.iter().enumerate() {
                                let def = app.db.get(cid);
                                let is_playable = playable.contains(&idx);
                                let bg =
                                    faction_color(def.and_then(|d| d.factions.first().copied()));
                                let title = def.map(|d| d.name.as_str()).unwrap_or(cid.as_str());
                                let stats_str = def
                                    .and_then(|d| match (d.attack, d.health) {
                                        (Some(a), Some(h)) => Some(format!(" {}/{}", a, h)),
                                        _ => None,
                                    })
                                    .unwrap_or_default();
                                let art_opt = hand_art[idx].clone();

                                hand.spawn((
                                    Button,
                                    UiAction::PlayHandCard(idx),
                                    Node {
                                        width: Val::Px(116.0),
                                        height: Val::Px(124.0),
                                        padding: UiRect::all(Val::Px(5.0)),
                                        flex_direction: FlexDirection::Column,
                                        justify_content: JustifyContent::SpaceBetween,
                                        border: UiRect::all(Val::Px(if is_playable {
                                            3.0
                                        } else {
                                            1.5
                                        })),
                                        ..default()
                                    },
                                    BackgroundColor(bg),
                                    BorderColor(if is_playable {
                                        Color::srgb(0.35, 1.0, 0.55)
                                    } else {
                                        Color::srgb(0.45, 0.45, 0.50)
                                    }),
                                ))
                                .with_children(|card| {
                                    if let Some(img_handle) = art_opt {
                                        card.spawn((
                                            ImageNode::new(img_handle),
                                            Node {
                                                width: Val::Percent(100.0),
                                                height: Val::Px(64.0),
                                                ..default()
                                            },
                                        ));
                                    }
                                    card.spawn((
                                        Text::new(format!("{}{}", title, stats_str)),
                                        TextFont {
                                            font_size: 12.0,
                                            ..default()
                                        },
                                        TextColor(Color::WHITE),
                                    ));
                                });
                            }
                        });
                    });
            }
        }
    }
}
