//! Fantasy Card Game — Bevy 0.15 + gilrs Cross-Platform Graphical Client (v0.6.0).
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
use crate::lan_session::{apply_local_trade_commit, LanEvent, LanRuntime};
use crate::layout::{DeviceFormFactor, LayoutProfile, LayoutSpec};
use crate::polish::{
    burst, hand_card_options, needs_picker, numpad_move, permanent_options, should_auto_pass,
    step_particles, FxStyle, NumpadKey, Particle, TargetOption, TravelFx, TUTORIAL_STEPS,
};
use crate::profile::{PlayerProfile, BOOSTER_INTERVAL_SECS};
use crate::screens::{
    AppScreen, BoosterScreenState, CampaignScreenState, CollectionScreenState, LanLobbyUiState,
    LanTradeUiState, MainMenuButton, MatchMode, VictoryButton, VictoryScreenState,
};
use bevy::audio::{AudioPlayer, AudioSource, PlaybackSettings, Volume};
use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;
use bevy::window::WindowResized;
use fcg_ai::{choose_action, Difficulty, MctsConfig};
use fcg_core::card::{CardDatabase, CardType, Faction};
use fcg_core::deck::build_starter_deck;
use fcg_core::rng::GameRng;
use fcg_core::state::{Action, GameState, PlayerId, TargetChoice};
use fcg_core::stats::{MatchOutcome, MatchStats, ProgressionSnapshot};
use fcg_core::ux::GameEvent;
use fcg_net::{NetMessage, SessionMode, MATCH_TCP_PORT};
use fcg_progression::campaign::{xp_for_level, XpActivity, CAMPAIGN_CHAPTERS};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

const CARDS_JSON: &str = include_str!("../../../data/cards.json");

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
                handle_text_input_for_lan_ip,
                handle_ui_button_clicks,
                track_card_hover,
                step_ai_lan_and_events,
                step_fx_and_auto_pass,
                rebuild_ui_when_dirty,
                render_fx_layer,
            )
                .chain(),
        )
        .run();
}

/// Pure headless smoke test verifying all v0.6.0 client subsystems without requiring a GPU/window.
pub fn run_headless_smoke_test() {
    let db = CardDatabase::from_json(CARDS_JSON).expect("cards.json must load");
    let credits = CreditsData::load_default();
    let bank = SfxBank::load_default();

    // 1. Fresh-install profile with randomized 40-card starter deck
    let mut profile = PlayerProfile::new_fresh_install(&db, 2026);
    assert_eq!(profile.active_deck.len(), 40);
    assert!(profile.deck_status(&db).is_ok());

    // 2. Campaign XP + level-up + 30-min booster timer -> 14-card pack
    profile.progress.record_campaign_win(0, 0, false);
    for _ in 0..30 {
        profile.play_timer.record_action();
        profile.play_timer.tick_active(60);
    }
    assert_eq!(profile.play_timer.finish_match(5, false), 1);
    let pack = profile.open_next_booster(&db, 777).expect("booster pack");
    assert_eq!(pack.len(), 14);

    // 3. Fast AI match + MatchStats
    let opp_deck = build_starter_deck(&db, Faction::Verdant);
    let mut state =
        GameState::new(&db, profile.active_deck.clone(), opp_deck, 42).expect("match init");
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

    // 4. Verify layouts, procedural SFX, supply badge, and LAN runtime version identity
    let l_port = LayoutSpec::compute(1080, 2400, DeviceFormFactor::Handheld);
    let l_land = LayoutSpec::compute(2400, 1080, DeviceFormFactor::Handheld);
    let l_tv = LayoutSpec::compute(1920, 1080, DeviceFormFactor::AndroidTv);
    let wav = bank.synthesize_wav("victory_fanfare").expect("fanfare wav");
    let lan = LanRuntime::new(CARDS_JSON, &profile.device_id);
    let supply_label = profile.format_supply_badge(db.get("0001").unwrap());

    println!(
        "SMOKE TEST OK: {} cards | Credits: {} ({}) | Profile: Lv{} ({} owned) | {} | Booster: 14 cards | LAN: v{} | Match: {:?} in {} turns | Layouts: {:?}/{:?}/{:?} | Fanfare WAV: {} bytes",
        db.len(),
        credits.studio_line,
        credits.website_display,
        profile.progress.level,
        profile.collection.owned.len(),
        supply_label,
        lan.local_version.game_semver,
        stats.outcome,
        stats.turns_played,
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
    profile: PlayerProfile,
    screen: AppScreen,
    form_factor: DeviceFormFactor,
    layout: LayoutSpec,
    input_router: InputRouter,
    menu_focus: usize,
    difficulty: Difficulty,
    match_mode: MatchMode,
    match_state: Option<GameState>,
    match_started_at: Option<Instant>,
    ai_rng: GameRng,
    ai_cooldown: f32,
    active_play_accum: f32,
    active_animations: Vec<ActiveAnimation>,
    pending_sfx: Vec<String>,
    victory_state: Option<VictoryScreenState>,
    campaign_ui: CampaignScreenState,
    collection_ui: CollectionScreenState,
    booster_ui: BoosterScreenState,
    lan_ui: LanLobbyUiState,
    trade_ui: LanTradeUiState,
    lan: LanRuntime,
    #[cfg(not(target_os = "android"))]
    art_dir: PathBuf,
    #[cfg(not(target_os = "android"))]
    art_known_files: HashSet<String>,
    art_handles: HashMap<String, Handle<Image>>,
    status_banner: String,
    dirty: bool,
    // v0.7.0 board feel
    picker: Option<TargetPickerState>,
    picker_focus: usize,
    hovered_card: Option<String>,
    auto_pass: bool,
    auto_pass_cooldown: f32,
    tutorial_open: bool,
    tutorial_step: usize,
    show_deep_hint: bool,
    numpad_focus: usize,
    travels: Vec<TravelFx>,
    particles: Vec<Particle>,
    fx_seed: u64,
    viewport: (f32, f32),
}

#[derive(Debug, Clone)]
struct TargetPickerState {
    title: String,
    options: Vec<TargetOption>,
}

impl GameAppState {
    fn new(form_factor: DeviceFormFactor, w: u32, h: u32) -> Self {
        let db = CardDatabase::from_json(CARDS_JSON).expect("Failed to load cards.json");
        let credits = CreditsData::load_default();
        let sfx_bank = SfxBank::load_default();
        let layout = LayoutSpec::compute(w, h, form_factor);
        let profile = PlayerProfile::load_or_create(&db);
        let tutorial_open = !profile.tutorial_seen;
        let lan = LanRuntime::new(CARDS_JSON, &profile.device_id);

        #[cfg(not(target_os = "android"))]
        let art_dir = std::env::var("FCG_ART_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("assets/cards"));

        #[cfg(not(target_os = "android"))]
        let mut art_known_files = HashSet::new();
        #[cfg(not(target_os = "android"))]
        if let Ok(entries) = std::fs::read_dir(&art_dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.ends_with(".webp") || name.ends_with(".png") {
                    if let Some(id) = name.split(['.', '-']).next() {
                        art_known_files.insert(id.to_string());
                    }
                }
            }
        }

        Self {
            db,
            credits,
            sfx_bank,
            audio_settings: AudioSettings::default(),
            profile,
            screen: AppScreen::MainMenu,
            form_factor,
            layout,
            input_router: InputRouter::default(),
            menu_focus: 0,
            difficulty: Difficulty::Normal,
            match_mode: MatchMode::QuickAi(Difficulty::Normal),
            match_state: None,
            match_started_at: None,
            ai_rng: GameRng::new(2026),
            ai_cooldown: 0.0,
            active_play_accum: 0.0,
            active_animations: Vec::new(),
            pending_sfx: Vec::new(),
            victory_state: None,
            campaign_ui: CampaignScreenState::default(),
            collection_ui: CollectionScreenState::default(),
            booster_ui: BoosterScreenState::default(),
            lan_ui: LanLobbyUiState::default(),
            trade_ui: LanTradeUiState::default(),
            lan,
            #[cfg(not(target_os = "android"))]
            art_dir,
            #[cfg(not(target_os = "android"))]
            art_known_files,
            art_handles: HashMap::new(),
            status_banner: "Welcome to Fantasy Card Game — By Melodium House".into(),
            dirty: true,
            picker: None,
            picker_focus: 0,
            hovered_card: None,
            auto_pass: false,
            auto_pass_cooldown: 0.0,
            tutorial_open,
            tutorial_step: 0,
            show_deep_hint: false,
            numpad_focus: 0,
            travels: Vec::new(),
            particles: Vec::new(),
            fx_seed: 0x9E37_79B9,
            viewport: (w as f32, h as f32),
        }
    }

    fn player_deck_or_fallback(&self) -> Vec<String> {
        if self.profile.deck_status(&self.db).is_ok() {
            self.profile.active_deck.clone()
        } else {
            build_starter_deck(&self.db, Faction::Verdant)
        }
    }

    fn start_ai_match(&mut self, mode: MatchMode, opp_faction: Option<Faction>) {
        let diff = match mode {
            MatchMode::QuickAi(d) | MatchMode::CampaignBattle { difficulty: d, .. } => d,
            _ => Difficulty::Normal,
        };
        self.difficulty = diff;
        self.match_mode = mode;
        let seed = self.ai_rng.next_u64();
        let d0 = self.player_deck_or_fallback();
        let opp_f = opp_faction.unwrap_or(match seed % 5 {
            0 => Faction::Verdant,
            1 => Faction::Frost,
            2 => Faction::Shadow,
            3 => Faction::Ember,
            _ => Faction::Dawn,
        });
        let d1 = build_starter_deck(&self.db, opp_f);
        let state = GameState::new(&self.db, d0, d1, seed).expect("valid match state");
        self.match_state = Some(state);
        self.match_started_at = Some(Instant::now());
        self.profile.play_timer.record_action();
        self.victory_state = None;
        self.active_animations.clear();
        self.pending_sfx.push("turn_start".into());
        self.screen = AppScreen::Match;
        self.status_banner = match mode {
            MatchMode::CampaignBattle {
                chapter,
                battle,
                is_boss,
                ..
            } => {
                if is_boss {
                    format!("Campaign Chapter {} BOSS Battle!", chapter)
                } else {
                    format!("Campaign Chapter {} — Battle {}", chapter, battle + 1)
                }
            }
            _ => format!("Quick Match vs. {:?} AI ({:?})", diff, opp_f),
        };
        self.dirty = true;
    }

    fn start_lan_host_match(&mut self, guest_deck: Vec<String>) {
        let seed = self.ai_rng.next_u64();
        let host_deck = self.player_deck_or_fallback();
        let valid_guest = if fcg_core::deck::validate_deck(&self.db, &guest_deck).is_ok() {
            guest_deck
        } else {
            build_starter_deck(&self.db, Faction::Ember)
        };
        let state =
            GameState::new(&self.db, host_deck, valid_guest, seed).expect("valid LAN state");
        self.lan.sync_host_state(&state);
        self.match_mode = MatchMode::LanHost;
        self.match_state = Some(state);
        self.match_started_at = Some(Instant::now());
        self.profile.play_timer.record_action();
        self.victory_state = None;
        self.active_animations.clear();
        self.pending_sfx.push("turn_start".into());
        self.screen = AppScreen::Match;
        self.status_banner = format!(
            "LAN Match (Host) vs. {}",
            self.lan.peer_name.as_deref().unwrap_or("Guest")
        );
        self.dirty = true;
    }

    fn finish_match(&mut self, conceded_early: bool) {
        let local_player = if self.match_mode == MatchMode::LanGuest {
            PlayerId::P1
        } else {
            PlayerId::P0
        };
        if let Some(state) = &self.match_state {
            let secs = self
                .match_started_at
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(60);
            let won = matches!(
                state.result,
                Some(fcg_core::state::GameResult::Winner(p)) if p == local_player
            );
            let level_before = self.profile.progress.level;
            let xp_earned = match self.match_mode {
                MatchMode::CampaignBattle {
                    chapter,
                    battle,
                    is_boss,
                    ..
                } if won => self
                    .profile
                    .progress
                    .record_campaign_win(chapter, battle, is_boss),
                MatchMode::LanHost | MatchMode::LanGuest if won => {
                    let xp = XpActivity::LocalMultiplayerWin.xp_amount();
                    self.profile.progress.add_xp(xp);
                    xp
                }
                _ if won => {
                    let xp = XpActivity::AiPracticeWin.xp_amount();
                    self.profile.progress.add_xp(xp);
                    xp
                }
                _ => {
                    let xp = XpActivity::CompletedMatchLoss.xp_amount();
                    self.profile.progress.add_xp(xp);
                    xp
                }
            };

            let packs_earned = self
                .profile
                .play_timer
                .finish_match(state.round, conceded_early);
            if packs_earned > 0 {
                self.pending_sfx.push("booster_earned".into());
            }
            let _ = self.profile.save_default();

            let prog = ProgressionSnapshot {
                xp_earned,
                level_before,
                level_after: self.profile.progress.level,
                xp_in_level: self.profile.progress.xp_in_level,
                xp_for_next_level: xp_for_level(self.profile.progress.level),
                booster_timer_secs: self.profile.booster_timer_secs(),
                booster_target_secs: BOOSTER_INTERVAL_SECS,
            };
            let stats = MatchStats::compute(&self.db, state, local_player, secs, prog);
            let end_sfx = match stats.outcome {
                MatchOutcome::Victory => "victory_fanfare",
                MatchOutcome::Defeat => "defeat_sting",
                MatchOutcome::Draw => "draw_chime",
            };
            self.pending_sfx.push(end_sfx.into());
            self.victory_state = Some(VictoryScreenState::new(
                stats,
                self.difficulty,
                self.match_mode,
            ));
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
                self.spawn_event_fx(&ev);
            }
        }
    }

    /// Spawn card-travel splines and particle bursts for attacks, spells, summons, draws, destruction.
    fn spawn_event_fx(&mut self, ev: &GameEvent) {
        let (vw, vh) = self.viewport;
        let style = match ev {
            GameEvent::CombatDeclared { .. } | GameEvent::DamageDealt { .. } => {
                Some(FxStyle::Attack)
            }
            GameEvent::StackPushed { .. } | GameEvent::StackResolved { .. } => Some(FxStyle::Spell),
            GameEvent::PermanentDestroyed { .. } => Some(FxStyle::Destroy),
            GameEvent::PermanentEnteredPlay { .. } | GameEvent::TokenCreated { .. } => {
                Some(FxStyle::Summon)
            }
            GameEvent::CardDrawn { .. } | GameEvent::LandPlayed { .. } => Some(FxStyle::Draw),
            _ => None,
        };
        let Some(style) = style else { return };
        let label = match ev {
            GameEvent::StackPushed { card_id, .. }
            | GameEvent::StackResolved { card_id, .. }
            | GameEvent::PermanentEnteredPlay { card_id, .. }
            | GameEvent::PermanentDestroyed { card_id, .. }
            | GameEvent::CardDrawn { card_id, .. }
            | GameEvent::LandPlayed { card_id, .. } => self
                .db
                .get(card_id)
                .map(|c| c.name.clone())
                .unwrap_or_default(),
            GameEvent::TokenCreated { token_name, .. } => token_name.clone(),
            GameEvent::CombatDeclared { .. } => "Attack!".into(),
            GameEvent::DamageDealt { .. } => "Hit!".into(),
            _ => String::new(),
        };
        let (from, to) = match style {
            FxStyle::Attack => ((vw * 0.5, vh * 0.62), (vw * 0.5, vh * 0.16)),
            FxStyle::Spell => ((vw * 0.35, vh * 0.88), (vw * 0.62, vh * 0.38)),
            FxStyle::Destroy => ((vw * 0.55, vh * 0.40), (vw * 0.55, vh * 0.40)),
            FxStyle::Summon => ((vw * 0.30, vh * 0.90), (vw * 0.45, vh * 0.62)),
            FxStyle::Draw => ((vw * 0.92, vh * 0.50), (vw * 0.50, vh * 0.90)),
        };
        if style != FxStyle::Destroy {
            self.travels.push(TravelFx::new(style, label, from, to));
        }
        self.fx_seed = self
            .fx_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1);
        self.particles.extend(burst(style, to, self.fx_seed));
        if self.particles.len() > 400 {
            let drop = self.particles.len() - 400;
            self.particles.drain(0..drop);
        }
    }

    fn local_actor(&self) -> PlayerId {
        if self.match_mode == MatchMode::LanGuest {
            PlayerId::P1
        } else {
            PlayerId::P0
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
    // Main Menu & Navigation
    OpenCampaign,
    StartMatch(Difficulty),
    OpenLanLobby,
    OpenCollection,
    OpenBoosters,
    OpenCredits,
    OpenCreditsUrl,
    BackToMenu,
    ToggleMute,
    AdjustMaster(f32),
    AdjustSfx(f32),
    AdjustMusic(f32),
    CycleLayoutPreview,
    QuitApp,
    // Campaign
    SelectChapter(u8),
    StartCampaignBattle {
        chapter: u8,
        battle: u8,
        is_boss: bool,
    },
    // Collection & Deck Builder
    FilterFaction(Option<Faction>),
    ToggleOwnedOnly,
    CollectionPage(isize),
    SelectCard(String),
    AddCardToDeck(String),
    RemoveCardFromDeck(String),
    // Boosters
    CrackBoosterPack,
    // LAN Lobby & Trade
    LanHostStart,
    LanJoinPeer(usize),
    LanJoinManualIp,
    LanDisconnect,
    LanStartDuel,
    LanOpenTrade,
    TradeToggleOffer(String),
    TradeLockOffer,
    TradeConfirmCommit,
    TradeAbort,
    // In-Match
    PlayHandCard(usize),
    PermanentClicked(u64),
    PickerChoose(usize),
    PickerCancel,
    ToggleAutoPass,
    OpenTutorial,
    TutorialNext,
    TutorialPrev,
    TutorialToggleDeep,
    TutorialClose,
    Numpad(NumpadKey),
    AttackAll,
    NoBlocks,
    PassPriority,
    Concede,
    VictoryButton(VictoryButton),
}

fn setup_scene(mut commands: Commands) {
    commands.spawn(Camera2d);
}

fn handle_window_resize(mut events: EventReader<WindowResized>, mut app: ResMut<GameAppState>) {
    for ev in events.read() {
        let w = ev.width.max(320.0) as u32;
        let h = ev.height.max(320.0) as u32;
        app.layout = LayoutSpec::compute(w, h, app.form_factor);
        app.viewport = (ev.width.max(320.0), ev.height.max(320.0));
        app.dirty = true;
    }
}

fn handle_text_input_for_lan_ip(
    mut key_evr: EventReader<KeyboardInput>,
    mut app: ResMut<GameAppState>,
) {
    if app.screen != AppScreen::LanLobby {
        return;
    }
    for ev in key_evr.read() {
        if !ev.state.is_pressed() {
            continue;
        }
        match ev.key_code {
            KeyCode::Backspace => {
                app.lan_ui.manual_ip.pop();
                app.dirty = true;
            }
            KeyCode::Digit0 | KeyCode::Numpad0 => {
                app.lan_ui.manual_ip.push('0');
                app.dirty = true;
            }
            KeyCode::Digit1 | KeyCode::Numpad1 => {
                app.lan_ui.manual_ip.push('1');
                app.dirty = true;
            }
            KeyCode::Digit2 | KeyCode::Numpad2 => {
                app.lan_ui.manual_ip.push('2');
                app.dirty = true;
            }
            KeyCode::Digit3 | KeyCode::Numpad3 => {
                app.lan_ui.manual_ip.push('3');
                app.dirty = true;
            }
            KeyCode::Digit4 | KeyCode::Numpad4 => {
                app.lan_ui.manual_ip.push('4');
                app.dirty = true;
            }
            KeyCode::Digit5 | KeyCode::Numpad5 => {
                app.lan_ui.manual_ip.push('5');
                app.dirty = true;
            }
            KeyCode::Digit6 | KeyCode::Numpad6 => {
                app.lan_ui.manual_ip.push('6');
                app.dirty = true;
            }
            KeyCode::Digit7 | KeyCode::Numpad7 => {
                app.lan_ui.manual_ip.push('7');
                app.dirty = true;
            }
            KeyCode::Digit8 | KeyCode::Numpad8 => {
                app.lan_ui.manual_ip.push('8');
                app.dirty = true;
            }
            KeyCode::Digit9 | KeyCode::Numpad9 => {
                app.lan_ui.manual_ip.push('9');
                app.dirty = true;
            }
            KeyCode::Period | KeyCode::NumpadDecimal => {
                app.lan_ui.manual_ip.push('.');
                app.dirty = true;
            }
            _ => {}
        }
    }
}

fn handle_keyboard_and_gamepad_input(
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    mut app: ResMut<GameAppState>,
    mut exit_writer: EventWriter<AppExit>,
) {
    let mut actions: Vec<SemanticUiAction> = Vec::new();

    // Keyboard parity
    if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::KeyW) {
        app.input_router.mode = InputMode::MouseKeyboard;
        actions.push(SemanticUiAction::NavigateUp);
    }
    if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::KeyS) {
        app.input_router.mode = InputMode::MouseKeyboard;
        actions.push(SemanticUiAction::NavigateDown);
    }
    if keys.just_pressed(KeyCode::ArrowLeft) || keys.just_pressed(KeyCode::KeyA) {
        app.input_router.mode = InputMode::MouseKeyboard;
        actions.push(SemanticUiAction::NavigateLeft);
    }
    if keys.just_pressed(KeyCode::ArrowRight) || keys.just_pressed(KeyCode::KeyD) {
        app.input_router.mode = InputMode::MouseKeyboard;
        actions.push(SemanticUiAction::NavigateRight);
    }
    if keys.just_pressed(KeyCode::Enter) {
        app.input_router.mode = InputMode::MouseKeyboard;
        actions.push(SemanticUiAction::Confirm);
    }
    if keys.just_pressed(KeyCode::Space) {
        app.input_router.mode = InputMode::MouseKeyboard;
        actions.push(SemanticUiAction::PassPriority);
    }
    if keys.just_pressed(KeyCode::Escape) {
        app.input_router.mode = InputMode::MouseKeyboard;
        actions.push(SemanticUiAction::Back);
    }
    if keys.just_pressed(KeyCode::KeyM) {
        app.audio_settings.muted = !app.audio_settings.muted;
        app.dirty = true;
    }

    // Xbox / Android Gamepad & TV Remote (via Bevy gilrs)
    for gp in &gamepads {
        let checks = [
            (GamepadButton::DPadUp, FcgGamepadButton::DpadUp),
            (GamepadButton::DPadDown, FcgGamepadButton::DpadDown),
            (GamepadButton::DPadLeft, FcgGamepadButton::DpadLeft),
            (GamepadButton::DPadRight, FcgGamepadButton::DpadRight),
            (GamepadButton::South, FcgGamepadButton::South),
            (GamepadButton::East, FcgGamepadButton::East),
            (GamepadButton::West, FcgGamepadButton::West),
            (GamepadButton::North, FcgGamepadButton::North),
            (GamepadButton::LeftTrigger, FcgGamepadButton::LeftBumper),
            (GamepadButton::RightTrigger, FcgGamepadButton::RightBumper),
            (GamepadButton::Start, FcgGamepadButton::Start),
        ];
        for (bevy_btn, fcg_btn) in checks {
            if gp.just_pressed(bevy_btn) {
                if let Some(a) = app
                    .input_router
                    .handle_gamepad(RawGamepadEvent::ButtonPressed(fcg_btn))
                {
                    actions.push(a);
                }
            }
        }
    }

    for action in actions {
        // Tutorial overlay captures navigation first
        if app.tutorial_open {
            match action {
                SemanticUiAction::NavigateRight | SemanticUiAction::Confirm => {
                    if app.tutorial_step + 1 < TUTORIAL_STEPS.len() {
                        app.tutorial_step += 1;
                    } else {
                        tutorial_close(&mut app);
                    }
                }
                SemanticUiAction::NavigateLeft => {
                    app.tutorial_step = app.tutorial_step.saturating_sub(1);
                }
                SemanticUiAction::NavigateUp | SemanticUiAction::NavigateDown => {
                    app.show_deep_hint = !app.show_deep_hint;
                }
                SemanticUiAction::Back => tutorial_close(&mut app),
                _ => {}
            }
            app.dirty = true;
            continue;
        }
        // Target picker overlay: D-pad/arrows move, A/Enter chooses, B/Esc cancels
        if app.picker.is_some() {
            let len = app
                .picker
                .as_ref()
                .map(|p| p.options.len())
                .unwrap_or(0)
                .max(1);
            match action {
                SemanticUiAction::NavigateLeft | SemanticUiAction::NavigateUp => {
                    app.picker_focus = (app.picker_focus + len - 1) % len;
                }
                SemanticUiAction::NavigateRight | SemanticUiAction::NavigateDown => {
                    app.picker_focus = (app.picker_focus + 1) % len;
                }
                SemanticUiAction::Confirm => {
                    let idx = app.picker_focus;
                    picker_choose(&mut app, idx);
                }
                SemanticUiAction::Back => app.picker = None,
                _ => {}
            }
            app.dirty = true;
            continue;
        }
        // LAN lobby numpad navigation with D-pad / arrows
        if app.screen == AppScreen::LanLobby {
            let moved = match action {
                SemanticUiAction::NavigateLeft => Some((-1, 0)),
                SemanticUiAction::NavigateRight => Some((1, 0)),
                SemanticUiAction::NavigateUp => Some((0, -1)),
                SemanticUiAction::NavigateDown => Some((0, 1)),
                _ => None,
            };
            if let Some((dx, dy)) = moved {
                app.numpad_focus = numpad_move(app.numpad_focus, dx, dy);
                app.dirty = true;
                continue;
            }
            if action == SemanticUiAction::Confirm {
                let key = NumpadKey::GRID[app.numpad_focus % 16];
                numpad_press(&mut app, key);
                continue;
            }
        }
        match app.screen {
            AppScreen::MainMenu => match action {
                SemanticUiAction::NavigateUp | SemanticUiAction::NavigateLeft => {
                    let len = MainMenuButton::ALL.len();
                    app.menu_focus = (app.menu_focus + len - 1) % len;
                    app.dirty = true;
                }
                SemanticUiAction::NavigateDown | SemanticUiAction::NavigateRight => {
                    app.menu_focus = (app.menu_focus + 1) % MainMenuButton::ALL.len();
                    app.dirty = true;
                }
                SemanticUiAction::Confirm => {
                    let btn = MainMenuButton::ALL[app.menu_focus % MainMenuButton::ALL.len()];
                    match btn {
                        MainMenuButton::Campaign => app.screen = AppScreen::Campaign,
                        MainMenuButton::PlayEasy => {
                            app.start_ai_match(MatchMode::QuickAi(Difficulty::Easy), None)
                        }
                        MainMenuButton::PlayNormal => {
                            app.start_ai_match(MatchMode::QuickAi(Difficulty::Normal), None)
                        }
                        MainMenuButton::PlayHard => {
                            app.start_ai_match(MatchMode::QuickAi(Difficulty::Hard), None)
                        }
                        MainMenuButton::LanMultiplayer => app.screen = AppScreen::LanLobby,
                        MainMenuButton::Collection => app.screen = AppScreen::CollectionDeckBuilder,
                        MainMenuButton::Boosters => app.screen = AppScreen::BoosterOpening,
                        MainMenuButton::Credits => app.screen = AppScreen::Credits,
                        MainMenuButton::ToggleMute => {
                            app.audio_settings.muted = !app.audio_settings.muted;
                        }
                        MainMenuButton::Quit => {
                            exit_writer.send(AppExit::Success);
                        }
                    }
                    app.dirty = true;
                }
                _ => {}
            },
            AppScreen::Campaign => match action {
                SemanticUiAction::NavigateUp | SemanticUiAction::NavigateLeft => {
                    app.campaign_ui.selected_chapter =
                        app.campaign_ui.selected_chapter.saturating_sub(1);
                    app.dirty = true;
                }
                SemanticUiAction::NavigateDown | SemanticUiAction::NavigateRight => {
                    app.campaign_ui.selected_chapter = (app.campaign_ui.selected_chapter + 1)
                        .min((CAMPAIGN_CHAPTERS.len() - 1) as u8);
                    app.dirty = true;
                }
                SemanticUiAction::Confirm => {
                    let ch = app.campaign_ui.selected_chapter;
                    if app.profile.progress.is_chapter_unlocked(ch) {
                        let def = &CAMPAIGN_CHAPTERS[ch as usize];
                        app.start_ai_match(
                            MatchMode::CampaignBattle {
                                chapter: ch,
                                battle: 0,
                                is_boss: false,
                                difficulty: if ch >= 3 {
                                    Difficulty::Hard
                                } else if ch >= 1 {
                                    Difficulty::Normal
                                } else {
                                    Difficulty::Easy
                                },
                            },
                            def.theme_faction,
                        );
                    }
                }
                SemanticUiAction::Back => {
                    app.screen = AppScreen::MainMenu;
                    app.dirty = true;
                }
                _ => {}
            },
            AppScreen::CollectionDeckBuilder => match action {
                SemanticUiAction::NavigateLeft => {
                    app.collection_ui.page = app.collection_ui.page.saturating_sub(1);
                    app.dirty = true;
                }
                SemanticUiAction::NavigateRight => {
                    app.collection_ui.page += 1;
                    app.dirty = true;
                }
                SemanticUiAction::Back => {
                    app.screen = AppScreen::MainMenu;
                    app.dirty = true;
                }
                _ => {}
            },
            AppScreen::BoosterOpening => match action {
                SemanticUiAction::Confirm => {
                    let seed = app.ai_rng.next_u64();
                    let app_ref = &mut *app;
                    match app_ref.profile.open_next_booster(&app_ref.db, seed) {
                        Ok(cards) => {
                            app.booster_ui.last_opened_cards = cards;
                            app.booster_ui.status_message =
                                "Opened 14-card booster pack! Supply caps updated.".into();
                            app.pending_sfx.push("victory_fanfare".into());
                        }
                        Err(e) => app.booster_ui.status_message = e,
                    }
                    app.dirty = true;
                }
                SemanticUiAction::Back => {
                    app.screen = AppScreen::MainMenu;
                    app.dirty = true;
                }
                _ => {}
            },
            AppScreen::LanLobby | AppScreen::LanTrade | AppScreen::Credits => {
                if action == SemanticUiAction::Back {
                    app.screen = AppScreen::MainMenu;
                    app.dirty = true;
                }
            }
            AppScreen::VictorySummary => match action {
                SemanticUiAction::NavigateLeft | SemanticUiAction::NavigateUp => {
                    if let Some(vs) = &mut app.victory_state {
                        vs.move_focus(-1);
                        app.dirty = true;
                    }
                }
                SemanticUiAction::NavigateRight | SemanticUiAction::NavigateDown => {
                    if let Some(vs) = &mut app.victory_state {
                        vs.move_focus(1);
                        app.dirty = true;
                    }
                }
                SemanticUiAction::Confirm => {
                    if let Some(vs) = app.victory_state.clone() {
                        match vs.selected_button() {
                            VictoryButton::Rematch => app.start_ai_match(vs.mode, None),
                            VictoryButton::ContinueCampaign => {
                                app.screen = AppScreen::Campaign;
                                app.dirty = true;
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
            AppScreen::Match => match action {
                SemanticUiAction::PassPriority => {
                    apply_local_player_action(&mut app, Action::PassPriority);
                }
                SemanticUiAction::Back => {
                    app.screen = AppScreen::MainMenu;
                    app.dirty = true;
                }
                SemanticUiAction::Confirm => {
                    play_hand_card_at(&mut app, 0);
                }
                _ => {}
            },
        }
    }
}

fn apply_local_player_action(app: &mut GameAppState, desired: Action) {
    app.profile.play_timer.record_action();
    if app.match_mode == MatchMode::LanGuest {
        let seq = app.lan.guest_view.as_ref().map(|v| v.last_seq).unwrap_or(0);
        if let Err(e) = app.lan.send(&NetMessage::SubmitAction {
            expected_seq: seq,
            action: desired,
        }) {
            app.status_banner = e;
        }
        app.dirty = true;
        return;
    }

    let app_ref = &mut *app;
    if let Some(st) = &mut app_ref.match_state {
        if st.priority_player != PlayerId::P0 || st.is_over() {
            return;
        }
        match st.apply_action(&app_ref.db, desired) {
            Ok(()) => {
                app.drain_engine_events();
                if app.match_mode == MatchMode::LanHost {
                    let app_ref = &mut *app;
                    if let Some(state_ref) = &app_ref.match_state {
                        app_ref.lan.sync_host_state(state_ref);
                    }
                }
                if app.match_state.as_ref().is_some_and(|s| s.is_over()) {
                    app.finish_match(false);
                }
            }
            Err(e) => {
                app.status_banner = format!("Action not legal right now: {}", e);
            }
        }
        app.dirty = true;
    }
}

fn play_hand_card_at(app: &mut GameAppState, hand_idx: usize) {
    if app.match_mode != MatchMode::LanGuest {
        let actor = app.local_actor();
        let options = app
            .match_state
            .as_ref()
            .map(|st| hand_card_options(&app.db, st, actor, hand_idx))
            .unwrap_or_default();
        if options.is_empty() {
            app.status_banner = "That card can't be played right now.".into();
            app.dirty = true;
            return;
        }
        if needs_picker(&options) {
            let name = app
                .match_state
                .as_ref()
                .and_then(|st| st.player(actor).hand.get(hand_idx).cloned())
                .and_then(|id| app.db.get(&id).map(|c| c.name.clone()))
                .unwrap_or_else(|| "Card".into());
            app.picker = Some(TargetPickerState {
                title: format!("Choose a target / mode for {}", name),
                options,
            });
            app.picker_focus = 0;
            app.pending_sfx.push("trigger_glow".into());
            app.dirty = true;
            return;
        }
        apply_local_player_action(app, options[0].action.clone());
        return;
    }

    // LAN guest: the host validates; offer visible targets from the synced view.
    let card_id = app
        .lan
        .guest_view
        .as_ref()
        .and_then(|v| v.my_hand.get(hand_idx).cloned());
    let Some(card_id) = card_id else { return };
    let ctype = app.db.get(&card_id).map(|c| c.card_type);
    let mk = |t: TargetChoice| match ctype {
        Some(CardType::Land) => Action::PlayLand {
            hand_index: hand_idx,
        },
        Some(CardType::Soldier) => Action::PlaySoldier {
            hand_index: hand_idx,
            target: t,
        },
        Some(CardType::Relic) => Action::PlayRelic {
            hand_index: hand_idx,
            target: t,
        },
        _ => Action::CastSpell {
            hand_index: hand_idx,
            chosen_x: 0,
            mode: 0,
            target: t,
        },
    };
    if ctype == Some(CardType::Land) {
        apply_local_player_action(app, mk(TargetChoice::None));
        return;
    }
    let mut options = vec![TargetOption {
        action: mk(TargetChoice::None),
        label: "No target".into(),
        permanent: None,
        player: None,
    }];
    options.push(TargetOption {
        action: mk(TargetChoice::Player(PlayerId::P0)),
        label: "Opponent".into(),
        permanent: None,
        player: Some(PlayerId::P0),
    });
    if let Some(v) = &app.lan.guest_view {
        for p in &v.permanents {
            options.push(TargetOption {
                action: mk(TargetChoice::Permanent(p.id)),
                label: format!(
                    "{} ({})",
                    p.name,
                    if p.controller == PlayerId::P1 {
                        "yours"
                    } else {
                        "enemy"
                    }
                ),
                permanent: Some(p.id),
                player: None,
            });
        }
    }
    let name = app
        .db
        .get(&card_id)
        .map(|c| c.name.clone())
        .unwrap_or_default();
    app.picker = Some(TargetPickerState {
        title: format!("Choose a target for {} (or 'No target')", name),
        options,
    });
    app.picker_focus = 0;
    app.dirty = true;
}

fn permanent_clicked(app: &mut GameAppState, pid: u64) {
    if app.match_mode == MatchMode::LanGuest {
        return;
    }
    let actor = app.local_actor();
    let options = app
        .match_state
        .as_ref()
        .map(|st| permanent_options(&app.db, st, actor, pid))
        .unwrap_or_default();
    if options.is_empty() {
        app.status_banner = "No ability available on that permanent right now.".into();
    } else if options.len() == 1 && !needs_picker(&options) {
        apply_local_player_action(app, options[0].action.clone());
        return;
    } else {
        app.picker = Some(TargetPickerState {
            title: "Choose an ability / target".into(),
            options,
        });
        app.picker_focus = 0;
    }
    app.dirty = true;
}

fn picker_choose(app: &mut GameAppState, idx: usize) {
    if let Some(p) = app.picker.take() {
        if let Some(opt) = p.options.get(idx) {
            apply_local_player_action(app, opt.action.clone());
        }
    }
    app.dirty = true;
}

fn tutorial_close(app: &mut GameAppState) {
    app.tutorial_open = false;
    if !app.profile.tutorial_seen {
        app.profile.tutorial_seen = true;
        let _ = app.profile.save_default();
    }
    app.dirty = true;
}

fn numpad_press(app: &mut GameAppState, key: NumpadKey) {
    if key == NumpadKey::Connect {
        let ip = app.lan_ui.manual_ip.clone();
        let app_ref = &mut *app;
        match app_ref.lan.join_ip(&ip, MATCH_TCP_PORT, &app_ref.profile) {
            Ok(()) => {
                app.lan_ui.status_banner = format!(
                    "Connecting to {}:{} — verifying version...",
                    ip, MATCH_TCP_PORT
                );
            }
            Err(e) => app.lan_ui.status_banner = e,
        }
    } else if key.apply(&mut app.lan_ui.manual_ip) {
        app.pending_sfx.push("ui_click".into());
    }
    app.dirty = true;
}

#[derive(Component)]
struct FxLayer;

/// Track mouse hover / touch-hold over card buttons to show the zoom preview.
fn track_card_hover(
    interactions: Query<(&Interaction, &UiAction), Changed<Interaction>>,
    mut app: ResMut<GameAppState>,
) {
    for (interaction, action) in &interactions {
        let card = match action {
            UiAction::PlayHandCard(idx) => {
                if app.match_mode == MatchMode::LanGuest {
                    app.lan
                        .guest_view
                        .as_ref()
                        .and_then(|v| v.my_hand.get(*idx).cloned())
                } else {
                    app.match_state
                        .as_ref()
                        .and_then(|st| st.player(PlayerId::P0).hand.get(*idx).cloned())
                }
            }
            UiAction::PermanentClicked(pid) => app
                .match_state
                .as_ref()
                .and_then(|st| st.permanents.iter().find(|p| p.id == *pid))
                .map(|p| p.card_id.clone())
                .or_else(|| {
                    app.lan
                        .guest_view
                        .as_ref()
                        .and_then(|v| v.permanents.iter().find(|p| p.id == *pid))
                        .map(|p| p.card_id.clone())
                }),
            UiAction::SelectCard(id) => Some(id.clone()),
            _ => None,
        };
        let Some(card) = card else { continue };
        match interaction {
            Interaction::Hovered | Interaction::Pressed => {
                if app.hovered_card.as_deref() != Some(card.as_str()) {
                    app.hovered_card = Some(card);
                    app.dirty = true;
                }
            }
            Interaction::None => {
                if app.hovered_card.as_deref() == Some(card.as_str()) {
                    app.hovered_card = None;
                    app.dirty = true;
                }
            }
        }
    }
}

/// Advance splines/particles and run Arena-style auto-pass.
fn step_fx_and_auto_pass(time: Res<Time>, mut app: ResMut<GameAppState>) {
    let dt = time.delta_secs();
    let had_fx = !app.travels.is_empty() || !app.particles.is_empty();
    for t in &mut app.travels {
        t.elapsed += dt;
    }
    // Burst particles when a travelling card/bolt lands.
    let landed: Vec<(FxStyle, (f32, f32))> = app
        .travels
        .iter()
        .filter(|t| t.done())
        .map(|t| (t.style, t.to))
        .collect();
    app.travels.retain(|t| !t.done());
    for (style, at) in landed {
        app.fx_seed = app
            .fx_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(7);
        let seed = app.fx_seed;
        app.particles.extend(burst(style, at, seed));
    }
    step_particles(&mut app.particles, dt);
    if had_fx {
        app.dirty = true;
    }

    if app.screen == AppScreen::Match && app.auto_pass && app.picker.is_none() && !app.tutorial_open
    {
        app.auto_pass_cooldown -= dt;
        if app.auto_pass_cooldown <= 0.0 && app.match_mode != MatchMode::LanGuest {
            let actor = app.local_actor();
            let pass = app
                .match_state
                .as_ref()
                .is_some_and(|st| should_auto_pass(&app.db, st, actor, true));
            if pass {
                apply_local_player_action(&mut app, Action::PassPriority);
                app.auto_pass_cooldown = 0.35;
            }
        }
    }
}

/// Draw travelling cards/bolts and particles on an absolute overlay layer.
fn render_fx_layer(
    mut commands: Commands,
    existing: Query<Entity, With<FxLayer>>,
    app: Res<GameAppState>,
) {
    if app.travels.is_empty() && app.particles.is_empty() && existing.is_empty() {
        return;
    }
    for e in &existing {
        commands.entity(e).despawn_recursive();
    }
    if app.screen != AppScreen::Match || (app.travels.is_empty() && app.particles.is_empty()) {
        return;
    }
    commands
        .spawn((
            FxLayer,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            ZIndex(50),
        ))
        .with_children(|layer| {
            for t in &app.travels {
                let (x, y) = t.position();
                let [r, g, b] = t.style.color();
                let fade = 1.0 - (t.progress() - 0.8).max(0.0) * 4.0;
                let (w, h) = if t.style == FxStyle::Spell {
                    (26.0, 26.0)
                } else {
                    (64.0, 90.0)
                };
                layer
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(x - w / 2.0),
                            top: Val::Px(y - h / 2.0),
                            width: Val::Px(w),
                            height: Val::Px(h),
                            border: UiRect::all(Val::Px(2.0)),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        BackgroundColor(Color::srgba(r, g, b, 0.85 * fade.max(0.0))),
                        BorderColor(Color::srgba(1.0, 1.0, 1.0, 0.8 * fade.max(0.0))),
                    ))
                    .with_children(|c| {
                        if t.style != FxStyle::Spell {
                            c.spawn((
                                Text::new(t.label.clone()),
                                TextFont {
                                    font_size: 9.0,
                                    ..default()
                                },
                                TextColor(Color::WHITE),
                            ));
                        }
                    });
            }
            for p in &app.particles {
                let a = (p.life / p.max_life).clamp(0.0, 1.0);
                layer.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(p.x),
                        top: Val::Px(p.y),
                        width: Val::Px(p.size),
                        height: Val::Px(p.size),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(p.color[0], p.color[1], p.color[2], a)),
                ));
            }
        });
}

fn handle_ui_button_clicks(
    mut interactions: Query<(&Interaction, &UiAction), Changed<Interaction>>,
    mut app: ResMut<GameAppState>,
    mut exit_writer: EventWriter<AppExit>,
) {
    for (interaction, action) in &mut interactions {
        if *interaction != Interaction::Pressed {
            continue;
        }
        app.input_router.mode = InputMode::Touch;
        match action.clone() {
            UiAction::OpenCampaign => {
                app.screen = AppScreen::Campaign;
                app.dirty = true;
            }
            UiAction::StartMatch(diff) => {
                app.start_ai_match(MatchMode::QuickAi(diff), None);
            }
            UiAction::OpenLanLobby => {
                app.screen = AppScreen::LanLobby;
                app.dirty = true;
            }
            UiAction::OpenCollection => {
                app.screen = AppScreen::CollectionDeckBuilder;
                app.dirty = true;
            }
            UiAction::OpenBoosters => {
                app.screen = AppScreen::BoosterOpening;
                app.dirty = true;
            }
            UiAction::OpenCredits => {
                app.screen = AppScreen::Credits;
                app.dirty = true;
            }
            UiAction::OpenCreditsUrl => {
                let opened = open_credits_url(&app.credits.website_url, app.form_factor);
                app.status_banner = if opened {
                    format!("Opened {}", app.credits.website_url)
                } else {
                    format!("Visit {}", app.credits.website_display)
                };
                app.dirty = true;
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
            UiAction::CycleLayoutPreview => {
                let next = match app.layout.profile {
                    LayoutProfile::PortraitPhone => (900, 430, DeviceFormFactor::Handheld),
                    LayoutProfile::LandscapePhone => (1280, 720, DeviceFormFactor::AndroidTv),
                    LayoutProfile::AndroidTv => (430, 900, DeviceFormFactor::Handheld),
                };
                app.form_factor = next.2;
                app.layout = LayoutSpec::compute(next.0, next.1, next.2);
                app.dirty = true;
            }
            UiAction::QuitApp => {
                exit_writer.send(AppExit::Success);
            }
            // Campaign
            UiAction::SelectChapter(ch) => {
                app.campaign_ui.selected_chapter = ch;
                app.dirty = true;
            }
            UiAction::StartCampaignBattle {
                chapter,
                battle,
                is_boss,
            } => {
                if app.profile.progress.is_chapter_unlocked(chapter) {
                    let def = &CAMPAIGN_CHAPTERS[chapter as usize];
                    let diff = if is_boss || chapter >= 3 {
                        Difficulty::Hard
                    } else if chapter >= 1 {
                        Difficulty::Normal
                    } else {
                        Difficulty::Easy
                    };
                    app.start_ai_match(
                        MatchMode::CampaignBattle {
                            chapter,
                            battle,
                            is_boss,
                            difficulty: diff,
                        },
                        def.theme_faction,
                    );
                }
            }
            // Collection & Deck Builder
            UiAction::FilterFaction(f) => {
                app.collection_ui.filter_faction = f;
                app.collection_ui.page = 0;
                app.dirty = true;
            }
            UiAction::ToggleOwnedOnly => {
                app.collection_ui.owned_only = !app.collection_ui.owned_only;
                app.collection_ui.page = 0;
                app.dirty = true;
            }
            UiAction::CollectionPage(delta) => {
                let next = (app.collection_ui.page as isize + delta).max(0) as usize;
                app.collection_ui.page = next;
                app.dirty = true;
            }
            UiAction::SelectCard(id) => {
                app.collection_ui.selected_card_id = id;
                app.dirty = true;
            }
            UiAction::AddCardToDeck(id) => {
                let app_ref = &mut *app;
                match app_ref.profile.add_card_to_deck(&app_ref.db, &id) {
                    Ok(()) => {
                        app.collection_ui.status_message = format!("Added #{} to active deck.", id)
                    }
                    Err(e) => app.collection_ui.status_message = e,
                }
                app.dirty = true;
            }
            UiAction::RemoveCardFromDeck(id) => {
                if app.profile.remove_card_from_deck(&id) {
                    app.collection_ui.status_message = format!("Removed #{} from active deck.", id);
                } else {
                    app.collection_ui.status_message =
                        format!("#{} is not in your active deck.", id);
                }
                app.dirty = true;
            }
            // Boosters
            UiAction::CrackBoosterPack => {
                let seed = app.ai_rng.next_u64();
                let app_ref = &mut *app;
                match app_ref.profile.open_next_booster(&app_ref.db, seed) {
                    Ok(cards) => {
                        app.booster_ui.last_opened_cards = cards;
                        app.booster_ui.status_message =
                            "Opened 14-card booster pack! Collection & supply caps updated.".into();
                        app.pending_sfx.push("victory_fanfare".into());
                    }
                    Err(e) => app.booster_ui.status_message = e,
                }
                app.dirty = true;
            }
            // LAN Lobby & Trade
            UiAction::LanHostStart => {
                match app.lan.start_hosting() {
                    Ok(port) => {
                        app.lan_ui.is_hosting = true;
                        app.lan_ui.status_banner = format!(
                            "Hosting on {}:{} (v{}) — advertising on local Wi-Fi...",
                            app.lan.local_ip, port, app.lan.local_version.game_semver
                        );
                    }
                    Err(e) => app.lan_ui.status_banner = e,
                }
                app.dirty = true;
            }
            UiAction::LanJoinPeer(idx) => {
                let peers = app.lan.discovered_peers();
                if let Some(peer) = peers.get(idx) {
                    let app_ref = &mut *app;
                    match app_ref.lan.join_peer(peer, &app_ref.profile) {
                        Ok(()) => {
                            app.lan_ui.status_banner = format!(
                                "Connecting to {} ({}) — verifying version...",
                                peer.peer.beacon.host_display_name, peer.host_ip
                            );
                        }
                        Err(reason) => {
                            app.lan_ui.status_banner = format!("Blocked: {}", reason);
                        }
                    }
                }
                app.dirty = true;
            }
            UiAction::LanJoinManualIp => {
                let ip = app.lan_ui.manual_ip.clone();
                let app_ref = &mut *app;
                match app_ref.lan.join_ip(&ip, MATCH_TCP_PORT, &app_ref.profile) {
                    Ok(()) => {
                        app.lan_ui.status_banner = format!(
                            "Connecting to {}:{} — verifying version...",
                            ip, MATCH_TCP_PORT
                        );
                    }
                    Err(e) => app.lan_ui.status_banner = e,
                }
                app.dirty = true;
            }
            UiAction::LanDisconnect => {
                app.lan.disconnect();
                app.lan_ui.is_hosting = false;
                app.lan_ui.connected_peer_name = None;
                app.lan_ui.status_banner = "Disconnected from LAN session.".into();
                app.dirty = true;
            }
            UiAction::LanStartDuel => {
                if app.lan.is_host && app.lan.handshake_ok {
                    let guest_deck = build_starter_deck(&app.db, Faction::Ember);
                    app.start_lan_host_match(guest_deck);
                } else if !app.lan.is_host && app.lan.handshake_ok {
                    app.match_mode = MatchMode::LanGuest;
                    app.screen = AppScreen::Match;
                    app.status_banner = "Waiting for LAN Host to deal opening hands...".into();
                    app.dirty = true;
                }
            }
            UiAction::LanOpenTrade => {
                if app.lan.handshake_ok {
                    let tid = format!("trade-{}", app.ai_rng.next_u64() % 1_000_000);
                    app.trade_ui = LanTradeUiState {
                        trade_id: tid,
                        status_message:
                            "Select owned cards to offer, then Lock and Confirm for atomic swap."
                                .into(),
                        ..default()
                    };
                    app.screen = AppScreen::LanTrade;
                    app.dirty = true;
                }
            }
            UiAction::TradeToggleOffer(serial) => {
                if let Some(pos) = app
                    .trade_ui
                    .my_offer_serials
                    .iter()
                    .position(|s| s == &serial)
                {
                    app.trade_ui.my_offer_serials.remove(pos);
                } else if app.trade_ui.my_offer_serials.len() < 10 {
                    app.trade_ui.my_offer_serials.push(serial);
                }
                // Editing resets locks & confirmations on both sides
                app.trade_ui.my_locked = false;
                app.trade_ui.peer_locked = false;
                app.trade_ui.my_confirmed = false;
                app.trade_ui.peer_confirmed = false;
                let offered_cards = app
                    .profile
                    .collection
                    .owned
                    .iter()
                    .filter(|c| app.trade_ui.my_offer_serials.contains(&c.serial))
                    .cloned()
                    .collect();
                let tid = app.trade_ui.trade_id.clone();
                let _ = app.lan.send(&NetMessage::TradeOfferUpdate {
                    trade_id: tid,
                    offered_cards,
                });
                app.dirty = true;
            }
            UiAction::TradeLockOffer => {
                app.trade_ui.my_locked = true;
                let tid = app.trade_ui.trade_id.clone();
                let _ = app.lan.send(&NetMessage::TradeLock { trade_id: tid });
                app.trade_ui.status_message = "Your offer is locked. Waiting for peer lock.".into();
                app.dirty = true;
            }
            UiAction::TradeConfirmCommit => {
                if app.trade_ui.my_locked && app.trade_ui.peer_locked {
                    app.trade_ui.my_confirmed = true;
                    let tid = app.trade_ui.trade_id.clone();
                    let _ = app.lan.send(&NetMessage::TradeConfirm { trade_id: tid });
                    if app.trade_ui.peer_confirmed {
                        let tid = app.trade_ui.trade_id.clone();
                        let _ = app.lan.send(&NetMessage::TradeCommit { trade_id: tid });
                        let peer_id = app
                            .lan
                            .peer_device_id
                            .clone()
                            .unwrap_or_else(|| "lan-peer".into());
                        let app_ref = &mut *app;
                        match apply_local_trade_commit(
                            &app_ref.db,
                            &mut app_ref.profile,
                            &app_ref.trade_ui.trade_id,
                            &app_ref.trade_ui.my_offer_serials,
                            &app_ref.trade_ui.peer_offer_cards,
                            &peer_id,
                        ) {
                            Ok((r, s)) => {
                                app.trade_ui.status_message = format!(
                                    "Atomic trade committed! Sent {}, received {}. Supply caps preserved.",
                                    s, r
                                );
                                app.trade_ui.my_offer_serials.clear();
                                app.trade_ui.peer_offer_cards.clear();
                                app.trade_ui.my_locked = false;
                                app.trade_ui.peer_locked = false;
                                app.trade_ui.my_confirmed = false;
                                app.trade_ui.peer_confirmed = false;
                                app.pending_sfx.push("victory_fanfare".into());
                            }
                            Err(e) => app.trade_ui.status_message = e,
                        }
                    } else {
                        app.trade_ui.status_message =
                            "Confirmed! Waiting for peer to confirm...".into();
                    }
                } else {
                    app.trade_ui.status_message =
                        "Both players must Lock their offers before Confirming.".into();
                }
                app.dirty = true;
            }
            UiAction::TradeAbort => {
                let tid = app.trade_ui.trade_id.clone();
                let _ = app.lan.send(&NetMessage::TradeAbort {
                    trade_id: tid,
                    reason: "Cancelled by player".into(),
                });
                app.screen = AppScreen::LanLobby;
                app.dirty = true;
            }
            // In-Match
            UiAction::PlayHandCard(idx) => play_hand_card_at(&mut app, idx),
            UiAction::PermanentClicked(pid) => permanent_clicked(&mut app, pid),
            UiAction::PickerChoose(i) => picker_choose(&mut app, i),
            UiAction::PickerCancel => {
                app.picker = None;
                app.dirty = true;
            }
            UiAction::ToggleAutoPass => {
                app.auto_pass = !app.auto_pass;
                app.status_banner = if app.auto_pass {
                    "Auto-Pass ON: passes automatically when you have nothing to do.".into()
                } else {
                    "Auto-Pass OFF".into()
                };
                app.dirty = true;
            }
            UiAction::OpenTutorial => {
                app.tutorial_open = true;
                app.tutorial_step = 0;
                app.dirty = true;
            }
            UiAction::TutorialNext => {
                if app.tutorial_step + 1 < TUTORIAL_STEPS.len() {
                    app.tutorial_step += 1;
                } else {
                    tutorial_close(&mut app);
                }
                app.dirty = true;
            }
            UiAction::TutorialPrev => {
                app.tutorial_step = app.tutorial_step.saturating_sub(1);
                app.dirty = true;
            }
            UiAction::TutorialToggleDeep => {
                app.show_deep_hint = !app.show_deep_hint;
                app.dirty = true;
            }
            UiAction::TutorialClose => tutorial_close(&mut app),
            UiAction::Numpad(k) => numpad_press(&mut app, k),
            UiAction::AttackAll => {
                let attackers = app
                    .match_state
                    .as_ref()
                    .map(|s| s.legal_attackers(&app.db, PlayerId::P0))
                    .unwrap_or_default();
                apply_local_player_action(&mut app, Action::DeclareAttackers { attackers });
            }
            UiAction::NoBlocks => {
                apply_local_player_action(
                    &mut app,
                    Action::DeclareBlockers {
                        assignments: vec![],
                    },
                );
            }
            UiAction::PassPriority => {
                apply_local_player_action(&mut app, Action::PassPriority);
            }
            UiAction::Concede => {
                let early = app.match_state.as_ref().is_some_and(|s| s.round < 3);
                apply_local_player_action(&mut app, Action::Concede);
                if app.screen == AppScreen::Match {
                    app.finish_match(early);
                }
            }
            UiAction::VictoryButton(btn) => match btn {
                VictoryButton::Rematch => {
                    let mode = app
                        .victory_state
                        .as_ref()
                        .map(|v| v.mode)
                        .unwrap_or(MatchMode::QuickAi(app.difficulty));
                    app.start_ai_match(mode, None);
                }
                VictoryButton::ContinueCampaign => {
                    app.screen = AppScreen::Campaign;
                    app.dirty = true;
                }
                VictoryButton::BackToMenu => {
                    app.screen = AppScreen::MainMenu;
                    app.dirty = true;
                }
            },
        }
    }
}

fn step_ai_lan_and_events(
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

    // Tick 30-minute active-play booster timer during matches
    if app.screen == AppScreen::Match {
        app.active_play_accum += dt;
        if app.active_play_accum >= 1.0 {
            let whole = app.active_play_accum as u64;
            app.active_play_accum -= whole as f32;
            app.profile.play_timer.tick_active(whole);
        }
    }

    // Poll LAN discovery & TCP messages when in LAN screens or LAN match
    if matches!(
        app.screen,
        AppScreen::LanLobby | AppScreen::LanTrade | AppScreen::Match
    ) {
        let mode = if app.screen == AppScreen::LanTrade {
            SessionMode::Trade
        } else {
            SessionMode::Duel
        };
        let profile_clone = app.profile.clone();
        let lan_events = app.lan.poll(&profile_clone, mode);
        for ev in lan_events {
            match ev {
                LanEvent::Connected { peer_name, is_host } => {
                    app.lan_ui.connected_peer_name = Some(peer_name.clone());
                    app.lan_ui.status_banner = format!(
                        "Connected to {} ({}) — Version handshake PASSED!",
                        peer_name,
                        if is_host { "Host" } else { "Guest" }
                    );
                    app.dirty = true;
                }
                LanEvent::VersionRejected { reason } => {
                    app.lan_ui.connected_peer_name = None;
                    app.lan_ui.status_banner = format!("Version Mismatch Refused: {}", reason);
                    app.dirty = true;
                }
                LanEvent::MatchStartedHost { guest_deck } => {
                    app.start_lan_host_match(guest_deck);
                }
                LanEvent::GuestViewUpdated(_) => {
                    if app.match_mode == MatchMode::LanGuest {
                        app.screen = AppScreen::Match;
                        app.dirty = true;
                    }
                }
                LanEvent::GuestActionReceived(act) => {
                    if app.match_mode == MatchMode::LanHost {
                        let app_ref = &mut *app;
                        if let Some(st) = &mut app_ref.match_state {
                            if st.priority_player == PlayerId::P1 {
                                let _ = st.apply_action(&app_ref.db, act);
                            }
                        }
                        app.drain_engine_events();
                        let app_ref = &mut *app;
                        if let Some(st) = &app_ref.match_state {
                            app_ref.lan.sync_host_state(st);
                        }
                        if app.match_state.as_ref().is_some_and(|s| s.is_over()) {
                            app.finish_match(false);
                        }
                        app.dirty = true;
                    }
                }
                LanEvent::TradeOfferReceived(cards) => {
                    app.trade_ui.peer_offer_cards = cards;
                    app.trade_ui.my_locked = false;
                    app.trade_ui.peer_locked = false;
                    app.trade_ui.my_confirmed = false;
                    app.trade_ui.peer_confirmed = false;
                    app.dirty = true;
                }
                LanEvent::TradePeerLocked => {
                    app.trade_ui.peer_locked = true;
                    app.dirty = true;
                }
                LanEvent::TradePeerConfirmed => {
                    app.trade_ui.peer_confirmed = true;
                    app.dirty = true;
                }
                LanEvent::TradeCommitted { .. } => {
                    let peer_id = app
                        .lan
                        .peer_device_id
                        .clone()
                        .unwrap_or_else(|| "lan-peer".into());
                    let app_ref = &mut *app;
                    if let Ok((r, s)) = apply_local_trade_commit(
                        &app_ref.db,
                        &mut app_ref.profile,
                        &app_ref.trade_ui.trade_id,
                        &app_ref.trade_ui.my_offer_serials,
                        &app_ref.trade_ui.peer_offer_cards,
                        &peer_id,
                    ) {
                        app.trade_ui.status_message = format!(
                            "Atomic trade committed! Sent {}, received {}. Supply caps preserved.",
                            s, r
                        );
                        app.trade_ui.my_offer_serials.clear();
                        app.trade_ui.peer_offer_cards.clear();
                        app.trade_ui.my_locked = false;
                        app.trade_ui.peer_locked = false;
                        app.trade_ui.my_confirmed = false;
                        app.trade_ui.peer_confirmed = false;
                        app.pending_sfx.push("victory_fanfare".into());
                    }
                    app.dirty = true;
                }
                LanEvent::TradeAborted { reason } => {
                    app.trade_ui.status_message = format!("Trade aborted: {}", reason);
                    app.screen = AppScreen::LanLobby;
                    app.dirty = true;
                }
                LanEvent::Disconnected { reason } => {
                    app.lan_ui.connected_peer_name = None;
                    app.lan_ui.status_banner = format!("LAN disconnected: {}", reason);
                    app.dirty = true;
                }
            }
        }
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

    // Step AI when it's P1's priority during an AI or Campaign match
    if app.screen == AppScreen::Match
        && !matches!(app.match_mode, MatchMode::LanHost | MatchMode::LanGuest)
    {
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
                    app.finish_match(false);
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

/// Load bundled card face WebP/PNG if present (desktop assets/cards/<id>.webp or Android APK assets/cards/<id>.webp).
fn try_load_card_art(
    app: &mut GameAppState,
    asset_server: &AssetServer,
    images: &Assets<Image>,
    card_id: &str,
) -> Option<Handle<Image>> {
    if let Some(h) = app.art_handles.get(card_id) {
        return if images.contains(h) {
            Some(h.clone())
        } else {
            None
        };
    }

    #[cfg(target_os = "android")]
    {
        let rel = format!("cards/{}.webp", card_id);
        let h: Handle<Image> = asset_server.load(rel);
        app.art_handles.insert(card_id.to_string(), h.clone());
        return if images.contains(&h) { Some(h) } else { None };
    }

    #[cfg(not(target_os = "android"))]
    {
        if app.art_known_files.contains(card_id) {
            let webp_path = app.art_dir.join(format!("{}.webp", card_id));
            let rel = if webp_path.exists() {
                format!("cards/{}.webp", card_id)
            } else if let Ok(entries) = std::fs::read_dir(&app.art_dir) {
                entries
                    .flatten()
                    .find_map(|e| {
                        let name = e.file_name().to_string_lossy().to_string();
                        if name.starts_with(card_id)
                            && (name.ends_with(".webp") || name.ends_with(".png"))
                        {
                            Some(format!("cards/{}", name))
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| format!("cards/{}.webp", card_id))
            } else {
                format!("cards/{}.webp", card_id)
            };
            let h: Handle<Image> = asset_server.load(rel);
            app.art_handles.insert(card_id.to_string(), h.clone());
            return if images.contains(&h) { Some(h) } else { None };
        }
        None
    }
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
                padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                margin: UiRect::all(Val::Px(3.0)),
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
                    font_size: 15.0,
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
    images: Res<Assets<Image>>,
    mut app: ResMut<GameAppState>,
) {
    if !app.dirty {
        return;
    }
    app.dirty = false;

    for e in &existing {
        commands.entity(e).despawn_recursive();
    }

    let pad = (app.layout.viewport_w as f32 * app.layout.safe_margin_ratio).max(12.0);
    let screen = app.screen;

    commands
        .spawn((
            UiRoot,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(pad)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                row_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .with_children(|root| match screen {
            AppScreen::MainMenu => build_main_menu_ui(root, &app),
            AppScreen::Campaign => build_campaign_ui(root, &app),
            AppScreen::CollectionDeckBuilder => {
                build_collection_ui(root, &mut app, &asset_server, &images)
            }
            AppScreen::BoosterOpening => build_booster_ui(root, &mut app, &asset_server, &images),
            AppScreen::LanLobby => build_lan_lobby_ui(root, &app),
            AppScreen::LanTrade => build_lan_trade_ui(root, &app),
            AppScreen::Credits => build_credits_ui(root, &app),
            AppScreen::VictorySummary => build_victory_ui(root, &app),
            AppScreen::Match => build_match_ui(root, &mut app, &asset_server, &images),
        });

    if app.screen == AppScreen::Match {
        if let Some(card_id) = app.hovered_card.clone() {
            commands.spawn(zoom_preview_bundle()).with_children(|z| {
                build_zoom_preview(z, &mut app, &asset_server, &images, &card_id)
            });
        }
        if app.picker.is_some() {
            commands
                .spawn(overlay_bundle(0.72))
                .with_children(|o| build_target_picker(o, &app));
        }
    }
    if app.tutorial_open {
        commands
            .spawn(overlay_bundle(0.82))
            .with_children(|o| build_tutorial_overlay(o, &app));
    }
}

fn build_main_menu_ui(root: &mut ChildBuilder, app: &GameAppState) {
    let timer_min = app.profile.booster_timer_secs() / 60;
    let timer_sec = app.profile.booster_timer_secs() % 60;
    let pending_packs = app.profile.total_pending_boosters();

    root.spawn(Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: Val::Px(6.0),
        ..default()
    })
    .with_children(|col| {
        col.spawn((
            Text::new("FANTASY CARD GAME"),
            TextFont {
                font_size: 36.0,
                ..default()
            },
            TextColor(Color::srgb(0.96, 0.86, 0.52)),
        ));
        col.spawn((
            Text::new(format!(
                "v{}  |  {}  |  Level {} ({}/{} XP)  |  Deck: {} cards  |  Booster Timer: {:02}:{:02}/30:00 ({} ready)",
                app.lan.local_version.game_semver,
                app.credits.studio_line,
                app.profile.progress.level,
                app.profile.progress.xp_in_level,
                xp_for_level(app.profile.progress.level),
                app.profile.active_deck.len(),
                timer_min,
                timer_sec,
                pending_packs
            )),
            TextFont {
                font_size: 14.0,
                ..default()
            },
            TextColor(Color::srgb(0.80, 0.84, 0.92)),
        ));

        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            justify_content: JustifyContent::Center,
            margin: UiRect::top(Val::Px(12.0)),
            ..default()
        })
        .with_children(|row| {
            let items: Vec<(String, UiAction, Color)> = vec![
                (
                    "Campaign (XP & Levels)".into(),
                    UiAction::OpenCampaign,
                    Color::srgb(0.24, 0.42, 0.62),
                ),
                (
                    "Quick AI: Easy".into(),
                    UiAction::StartMatch(Difficulty::Easy),
                    Color::srgb(0.18, 0.46, 0.28),
                ),
                (
                    "Quick AI: Normal".into(),
                    UiAction::StartMatch(Difficulty::Normal),
                    Color::srgb(0.22, 0.36, 0.54),
                ),
                (
                    "Quick AI: Hard".into(),
                    UiAction::StartMatch(Difficulty::Hard),
                    Color::srgb(0.54, 0.22, 0.20),
                ),
                (
                    "LAN Multiplayer & Trade".into(),
                    UiAction::OpenLanLobby,
                    Color::srgb(0.46, 0.30, 0.58),
                ),
                (
                    format!("Collection & Deck ({} owned)", app.profile.collection.owned.len()),
                    UiAction::OpenCollection,
                    Color::srgb(0.48, 0.38, 0.18),
                ),
                (
                    format!("Booster Packs ({} ready)", pending_packs),
                    UiAction::OpenBoosters,
                    Color::srgb(0.56, 0.36, 0.14),
                ),
                (
                    "How to Play (Tutorial)".into(),
                    UiAction::OpenTutorial,
                    Color::srgb(0.22, 0.40, 0.46),
                ),
                (
                    "Credits".into(),
                    UiAction::OpenCredits,
                    Color::srgb(0.30, 0.32, 0.42),
                ),
                (
                    if app.audio_settings.muted {
                        "Audio: MUTED".into()
                    } else {
                        format!("Audio: ON ({}%)", (app.audio_settings.master_volume * 100.0) as u32)
                    },
                    UiAction::ToggleMute,
                    Color::srgb(0.28, 0.30, 0.36),
                ),
                ("Quit".into(), UiAction::QuitApp, Color::srgb(0.36, 0.20, 0.22)),
            ];
            for (idx, (label, act, bg)) in items.into_iter().enumerate() {
                spawn_btn(row, &label, act, bg, app.menu_focus == idx);
            }
        });

        // Audio sliders + layout preview
        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            justify_content: JustifyContent::Center,
            margin: UiRect::top(Val::Px(8.0)),
            ..default()
        })
        .with_children(|row| {
            spawn_btn(row, "Master -", UiAction::AdjustMaster(-0.1), Color::srgb(0.22, 0.24, 0.30), false);
            spawn_btn(row, "Master +", UiAction::AdjustMaster(0.1), Color::srgb(0.22, 0.24, 0.30), false);
            spawn_btn(row, "SFX -", UiAction::AdjustSfx(-0.1), Color::srgb(0.22, 0.24, 0.30), false);
            spawn_btn(row, "SFX +", UiAction::AdjustSfx(0.1), Color::srgb(0.22, 0.24, 0.30), false);
            spawn_btn(row, "Music -", UiAction::AdjustMusic(-0.1), Color::srgb(0.22, 0.24, 0.30), false);
            spawn_btn(row, "Music +", UiAction::AdjustMusic(0.1), Color::srgb(0.22, 0.24, 0.30), false);
            spawn_btn(
                row,
                &format!("Layout: {:?}", app.layout.profile),
                UiAction::CycleLayoutPreview,
                Color::srgb(0.26, 0.32, 0.42),
                false,
            );
        });
    });

    root.spawn((
        Text::new(format!(
            "{}  |  Input: {:?}  |  Touch / Mouse / Keyboard / Xbox Controller supported",
            app.status_banner, app.input_router.mode
        )),
        TextFont {
            font_size: 13.0,
            ..default()
        },
        TextColor(Color::srgb(0.70, 0.74, 0.82)),
    ));
}

fn build_campaign_ui(root: &mut ChildBuilder, app: &GameAppState) {
    root.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(8.0),
        ..default()
    })
    .with_children(|col| {
        col.spawn((
            Text::new(format!(
                "CAMPAIGN  |  Level {} ({}/{} XP)  |  Bonus Boosters: {}  |  Shards: {}",
                app.profile.progress.level,
                app.profile.progress.xp_in_level,
                xp_for_level(app.profile.progress.level),
                app.profile.progress.bonus_boosters_earned,
                app.profile.progress.cosmetic_shards
            )),
            TextFont {
                font_size: 22.0,
                ..default()
            },
            TextColor(Color::srgb(0.96, 0.86, 0.52)),
        ));

        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|row| {
            for ch in &CAMPAIGN_CHAPTERS {
                let unlocked = app.profile.progress.is_chapter_unlocked(ch.index);
                let label = if unlocked {
                    ch.title.to_string()
                } else {
                    format!("{} [LOCKED]", ch.title)
                };
                let bg = if unlocked {
                    faction_color(ch.theme_faction)
                } else {
                    Color::srgb(0.20, 0.20, 0.24)
                };
                spawn_btn(
                    row,
                    &label,
                    UiAction::SelectChapter(ch.index),
                    bg,
                    app.campaign_ui.selected_chapter == ch.index,
                );
            }
        });

        let ch_idx = app.campaign_ui.selected_chapter as usize;
        let def = &CAMPAIGN_CHAPTERS[ch_idx.min(CAMPAIGN_CHAPTERS.len() - 1)];
        let unlocked = app.profile.progress.is_chapter_unlocked(def.index);

        col.spawn((
            Text::new(format!(
                "{} — {} (Defeat all battles to unlock next chapter; Boss awards +200 XP & Bonus Booster)",
                def.title,
                if unlocked { "UNLOCKED" } else { "Complete previous chapter to unlock" }
            )),
            TextFont {
                font_size: 15.0,
                ..default()
            },
            TextColor(Color::WHITE),
        ));

        if unlocked {
            col.spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|row| {
                for b in 0..def.regular_battles {
                    let key = format!("c{}-b{}", def.index, b);
                    let done = app.profile.progress.completed_battles.contains(&key);
                    let label = if done {
                        format!("Battle {} [WON]", b + 1)
                    } else {
                        format!("Battle {}", b + 1)
                    };
                    spawn_btn(
                        row,
                        &label,
                        UiAction::StartCampaignBattle {
                            chapter: def.index,
                            battle: b,
                            is_boss: false,
                        },
                        if done {
                            Color::srgb(0.20, 0.44, 0.28)
                        } else {
                            Color::srgb(0.24, 0.34, 0.50)
                        },
                        false,
                    );
                }
                if def.has_boss {
                    let boss_done = app.profile.progress.defeated_bosses.contains(&def.index);
                    spawn_btn(
                        row,
                        if boss_done { "Chapter Boss [DEFEATED]" } else { "Chapter Boss (+Booster)" },
                        UiAction::StartCampaignBattle {
                            chapter: def.index,
                            battle: def.regular_battles,
                            is_boss: true,
                        },
                        Color::srgb(0.58, 0.20, 0.22),
                        false,
                    );
                }
            });
        }
    });

    spawn_btn(
        root,
        "Back to Main Menu",
        UiAction::BackToMenu,
        Color::srgb(0.28, 0.30, 0.38),
        false,
    );
}

fn build_collection_ui(
    root: &mut ChildBuilder,
    app: &mut GameAppState,
    asset_server: &AssetServer,
    images: &Assets<Image>,
) {
    let deck_ok = app.profile.deck_status(&app.db);
    let deck_banner = match &deck_ok {
        Ok(()) => format!(
            "Active Deck: {} cards [LEGAL]",
            app.profile.active_deck.len()
        ),
        Err(e) => format!(
            "Active Deck: {} cards [{}]",
            app.profile.active_deck.len(),
            e
        ),
    };

    // Filter cards
    let filter_f = app.collection_ui.filter_faction;
    let owned_only = app.collection_ui.owned_only;
    let mut matching_ids: Vec<String> = app
        .db
        .all()
        .iter()
        .filter(|c| {
            let f_ok = filter_f.is_none_or(|f| c.factions.contains(&f));
            let o_ok = !owned_only
                || c.supply_cap.is_none()
                || app.profile.collection.owned_count(&c.id) > 0;
            f_ok && o_ok
        })
        .map(|c| c.id.clone())
        .collect();
    matching_ids.sort();

    let per_page = 12usize;
    let max_page = matching_ids.len().saturating_sub(1) / per_page;
    if app.collection_ui.page > max_page {
        app.collection_ui.page = max_page;
    }
    let start = app.collection_ui.page * per_page;
    let page_ids: Vec<String> = matching_ids
        .iter()
        .skip(start)
        .take(per_page)
        .cloned()
        .collect();
    let selected_id = app.collection_ui.selected_card_id.clone();

    // Preload card art handles
    let mut art_map: HashMap<String, Handle<Image>> = HashMap::new();
    for id in &page_ids {
        if let Some(h) = try_load_card_art(app, asset_server, images, id) {
            art_map.insert(id.clone(), h);
        }
    }
    if let Some(h) = try_load_card_art(app, asset_server, images, &selected_id) {
        art_map.insert(selected_id.clone(), h);
    }

    root.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(6.0),
        ..default()
    })
    .with_children(|col| {
        col.spawn((
            Text::new(format!(
                "COLLECTION & DECK BUILDER  |  {}  |  Page {}/{}",
                deck_banner,
                app.collection_ui.page + 1,
                max_page + 1
            )),
            TextFont {
                font_size: 18.0,
                ..default()
            },
            TextColor(Color::srgb(0.96, 0.86, 0.52)),
        ));

        // Filter bar
        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|row| {
            spawn_btn(
                row,
                "All",
                UiAction::FilterFaction(None),
                Color::srgb(0.28, 0.30, 0.38),
                filter_f.is_none(),
            );
            for f in [
                Faction::Verdant,
                Faction::Frost,
                Faction::Shadow,
                Faction::Ember,
                Faction::Dawn,
            ] {
                spawn_btn(
                    row,
                    &format!("{:?}", f),
                    UiAction::FilterFaction(Some(f)),
                    faction_color(Some(f)),
                    filter_f == Some(f),
                );
            }
            spawn_btn(
                row,
                if owned_only {
                    "Owned: YES"
                } else {
                    "Owned: ALL"
                },
                UiAction::ToggleOwnedOnly,
                Color::srgb(0.32, 0.36, 0.44),
                owned_only,
            );
            spawn_btn(
                row,
                "< Prev",
                UiAction::CollectionPage(-1),
                Color::srgb(0.24, 0.26, 0.32),
                false,
            );
            spawn_btn(
                row,
                "Next >",
                UiAction::CollectionPage(1),
                Color::srgb(0.24, 0.26, 0.32),
                false,
            );
        });

        // Card grid (each card shows its Supply Cap!)
        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|grid| {
            for id in &page_ids {
                if let Some(card) = app.db.get(id) {
                    let owned = if card.supply_cap.is_none() {
                        "∞".to_string()
                    } else {
                        app.profile.collection.owned_count(id).to_string()
                    };
                    let in_deck = app.profile.deck_count(id);
                    let supply = app.profile.format_supply_badge(card);
                    let is_sel = *id == selected_id;
                    let bg = faction_color(card.factions.first().copied());

                    grid.spawn((
                        Button,
                        UiAction::SelectCard(id.clone()),
                        Node {
                            width: Val::Px(170.0),
                            padding: UiRect::all(Val::Px(6.0)),
                            margin: UiRect::all(Val::Px(3.0)),
                            border: UiRect::all(Val::Px(if is_sel { 3.0 } else { 1.0 })),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(3.0),
                            ..default()
                        },
                        BackgroundColor(bg),
                        BorderColor(if is_sel {
                            Color::srgb(1.0, 0.85, 0.35)
                        } else {
                            Color::srgb(0.55, 0.58, 0.65)
                        }),
                    ))
                    .with_children(|tile| {
                        if let Some(h) = art_map.get(id) {
                            tile.spawn((
                                ImageNode::new(h.clone()),
                                Node {
                                    width: Val::Px(90.0),
                                    height: Val::Px(126.0),
                                    ..default()
                                },
                            ));
                        }
                        tile.spawn((
                            Text::new(format!("#{} {}", card.id, card.name)),
                            TextFont {
                                font_size: 13.0,
                                ..default()
                            },
                            TextColor(Color::WHITE),
                        ));
                        tile.spawn((
                            Text::new(format!("{} | Owned: {} | Deck: {}", supply, owned, in_deck)),
                            TextFont {
                                font_size: 11.0,
                                ..default()
                            },
                            TextColor(Color::srgb(0.95, 0.92, 0.72)),
                        ));
                    });
                }
            }
        });

        // Selected card inspector + Add/Remove Deck controls
        if let Some(card) = app.db.get(&selected_id) {
            let supply = app.profile.format_supply_badge(card);
            col.spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                padding: UiRect::all(Val::Px(8.0)),
                ..default()
            })
            .with_children(|insp| {
                insp.spawn((
                    Text::new(format!(
                        "Selected: #{} {} ({:?}, Cost {}) — {} — {}",
                        card.id,
                        card.name,
                        card.card_type,
                        card.cost.total(0),
                        supply,
                        card.rules_text
                    )),
                    TextFont {
                        font_size: 13.0,
                        ..default()
                    },
                    TextColor(Color::WHITE),
                ));
                spawn_btn(
                    insp,
                    "+ Add to Deck",
                    UiAction::AddCardToDeck(selected_id.clone()),
                    Color::srgb(0.20, 0.48, 0.28),
                    false,
                );
                spawn_btn(
                    insp,
                    "- Remove",
                    UiAction::RemoveCardFromDeck(selected_id.clone()),
                    Color::srgb(0.50, 0.22, 0.22),
                    false,
                );
            });
        }
    });

    root.spawn(Node {
        flex_direction: FlexDirection::Row,
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        ..default()
    })
    .with_children(|bot| {
        bot.spawn((
            Text::new(&app.collection_ui.status_message),
            TextFont {
                font_size: 13.0,
                ..default()
            },
            TextColor(Color::srgb(0.82, 0.88, 0.96)),
        ));
        spawn_btn(
            bot,
            "Back to Main Menu",
            UiAction::BackToMenu,
            Color::srgb(0.28, 0.30, 0.38),
            false,
        );
    });
}

fn build_booster_ui(
    root: &mut ChildBuilder,
    app: &mut GameAppState,
    asset_server: &AssetServer,
    images: &Assets<Image>,
) {
    let pending = app.profile.total_pending_boosters();
    let secs = app.profile.booster_timer_secs();
    let opened = app.booster_ui.last_opened_cards.clone();

    let mut art_map: HashMap<String, Handle<Image>> = HashMap::new();
    for inst in &opened {
        if let Some(h) = try_load_card_art(app, asset_server, images, &inst.card_id) {
            art_map.insert(inst.card_id.clone(), h);
        }
    }

    root.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(8.0),
        ..default()
    })
    .with_children(|col| {
        col.spawn((
            Text::new(format!(
                "BOOSTER PACKS (14 Cards / Pack — 1 Pack per 30 Min Active Play)  |  Pending: {}  |  Timer: {:02}:{:02}/30:00",
                pending,
                secs / 60,
                secs % 60
            )),
            TextFont { font_size: 20.0, ..default() },
            TextColor(Color::srgb(0.96, 0.86, 0.52)),
        ));

        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            ..default()
        })
        .with_children(|row| {
            spawn_btn(
                row,
                &format!("Open 14-Card Booster Pack ({} ready)", pending),
                UiAction::CrackBoosterPack,
                if pending > 0 {
                    Color::srgb(0.62, 0.40, 0.14)
                } else {
                    Color::srgb(0.26, 0.26, 0.30)
                },
                pending > 0,
            );
            spawn_btn(row, "Back to Main Menu", UiAction::BackToMenu, Color::srgb(0.28, 0.30, 0.38), false);
        });

        col.spawn((
            Text::new(&app.booster_ui.status_message),
            TextFont { font_size: 14.0, ..default() },
            TextColor(Color::WHITE),
        ));

        if !opened.is_empty() {
            col.spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|grid| {
                for inst in &opened {
                    if let Some(card) = app.db.get(&inst.card_id) {
                        let supply = app.profile.format_supply_badge(card);
                        grid.spawn((
                            Node {
                                width: Val::Px(155.0),
                                padding: UiRect::all(Val::Px(6.0)),
                                margin: UiRect::all(Val::Px(3.0)),
                                flex_direction: FlexDirection::Column,
                                ..default()
                            },
                            BackgroundColor(faction_color(card.factions.first().copied())),
                        ))
                        .with_children(|c| {
                            if let Some(h) = art_map.get(&inst.card_id) {
                                c.spawn((
                                    ImageNode::new(h.clone()),
                                    Node {
                                        width: Val::Px(80.0),
                                        height: Val::Px(112.0),
                                        ..default()
                                    },
                                ));
                            }
                            c.spawn((
                                Text::new(format!("#{} {} ({:?})", card.id, card.name, card.rarity)),
                                TextFont { font_size: 12.0, ..default() },
                                TextColor(Color::WHITE),
                            ));
                            c.spawn((
                                Text::new(supply),
                                TextFont { font_size: 10.0, ..default() },
                                TextColor(Color::srgb(0.95, 0.90, 0.65)),
                            ));
                        });
                    }
                }
            });
        }
    });
}

fn build_lan_lobby_ui(root: &mut ChildBuilder, app: &GameAppState) {
    let peers = app.lan.discovered_peers();
    root.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(8.0),
        ..default()
    })
    .with_children(|col| {
        col.spawn((
            Text::new(format!(
                "LAN MULTIPLAYER & TRADING  |  Your IP: {}  |  Version: v{} (Strict Same-Version Handshake)",
                app.lan.local_ip, app.lan.local_version.game_semver
            )),
            TextFont { font_size: 20.0, ..default() },
            TextColor(Color::srgb(0.96, 0.86, 0.52)),
        ));

        col.spawn((
            Text::new(&app.lan_ui.status_banner),
            TextFont { font_size: 14.0, ..default() },
            TextColor(Color::srgb(0.84, 0.92, 1.0)),
        ));

        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|row| {
            spawn_btn(row, "Host LAN Session", UiAction::LanHostStart, Color::srgb(0.20, 0.46, 0.30), false);
            spawn_btn(
                row,
                &format!("Join Manual IP ({}:{})", app.lan_ui.manual_ip, MATCH_TCP_PORT),
                UiAction::LanJoinManualIp,
                Color::srgb(0.24, 0.36, 0.56),
                false,
            );
            if app.lan.handshake_ok {
                spawn_btn(row, "Start Head-to-Head Match", UiAction::LanStartDuel, Color::srgb(0.56, 0.24, 0.20), true);
                spawn_btn(row, "Open Atomic LAN Trade", UiAction::LanOpenTrade, Color::srgb(0.54, 0.38, 0.16), false);
            }
            if app.lan.is_host || app.lan.connection.is_some() {
                spawn_btn(row, "Disconnect", UiAction::LanDisconnect, Color::srgb(0.38, 0.20, 0.22), false);
            }
        });

        col.spawn((
            Text::new(format!("Host IP: [{}]   (on-screen numpad works with touch, mouse, and controller)", app.lan_ui.manual_ip)),
            TextFont { font_size: 16.0, ..default() },
            TextColor(Color::srgb(0.98, 0.92, 0.66)),
        ));
        col.spawn(Node {
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .with_children(|pad| {
            for row_i in 0..4 {
                pad.spawn(Node { flex_direction: FlexDirection::Row, ..default() })
                    .with_children(|row| {
                        for col_i in 0..4 {
                            let idx = row_i * 4 + col_i;
                            if row_i == 3 && (col_i == 1 || col_i == 3) {
                                continue; // 0 and Connect span visually via duplicates skipped
                            }
                            let key = NumpadKey::GRID[idx];
                            let bg = match key {
                                NumpadKey::Connect => Color::srgb(0.20, 0.48, 0.30),
                                NumpadKey::Backspace | NumpadKey::Clear => Color::srgb(0.40, 0.28, 0.26),
                                _ => Color::srgb(0.24, 0.28, 0.38),
                            };
                            spawn_btn(row, key.label(), UiAction::Numpad(key), bg, app.numpad_focus == idx);
                        }
                    });
            }
        });

        col.spawn((
            Text::new("Discovered Same-Network Peers (incompatible versions shown greyed out with reason):"),
            TextFont { font_size: 14.0, ..default() },
            TextColor(Color::WHITE),
        ));

        if peers.is_empty() {
            col.spawn((
                Text::new("No LAN hosts detected yet. Tap 'Host LAN Session' on one device or type Host IP (0-9, '.', Backspace)."),
                TextFont { font_size: 13.0, ..default() },
                TextColor(Color::srgb(0.68, 0.72, 0.80)),
            ));
        } else {
            for (idx, tracked) in peers.iter().enumerate() {
                let compat = tracked.peer.compatible;
                let label = if compat {
                    format!(
                        "JOIN {} ({}:{}) — {} [COMPATIBLE]",
                        tracked.peer.beacon.host_display_name,
                        tracked.host_ip,
                        tracked.peer.beacon.tcp_port,
                        tracked.peer.version_label
                    )
                } else {
                    format!(
                        "{} ({}) — {} [INCOMPATIBLE: {}]",
                        tracked.peer.beacon.host_display_name,
                        tracked.host_ip,
                        tracked.peer.version_label,
                        tracked
                            .peer
                            .mismatch_reason
                            .as_deref()
                            .unwrap_or("Version mismatch")
                    )
                };
                // Greyed out on mismatch, green when compatible
                let bg = if compat {
                    Color::srgb(0.20, 0.44, 0.28)
                } else {
                    Color::srgb(0.24, 0.24, 0.26)
                };
                spawn_btn(col, &label, UiAction::LanJoinPeer(idx), bg, false);
            }
        }
    });

    spawn_btn(
        root,
        "Back to Main Menu",
        UiAction::BackToMenu,
        Color::srgb(0.28, 0.30, 0.38),
        false,
    );
}

fn build_lan_trade_ui(root: &mut ChildBuilder, app: &GameAppState) {
    root.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(8.0),
        ..default()
    })
    .with_children(|col| {
        col.spawn((
            Text::new(format!(
                "ATOMIC LAN TRADE ({})  |  Your Offer: {} cards ({})  |  Peer Offer: {} cards ({})",
                app.trade_ui.trade_id,
                app.trade_ui.my_offer_serials.len(),
                if app.trade_ui.my_locked { "LOCKED" } else { "Editing" },
                app.trade_ui.peer_offer_cards.len(),
                if app.trade_ui.peer_locked { "LOCKED" } else { "Editing" }
            )),
            TextFont { font_size: 18.0, ..default() },
            TextColor(Color::srgb(0.96, 0.86, 0.52)),
        ));

        col.spawn((
            Text::new(&app.trade_ui.status_message),
            TextFont { font_size: 14.0, ..default() },
            TextColor(Color::WHITE),
        ));

        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|row| {
            spawn_btn(row, "1. Lock Offer", UiAction::TradeLockOffer, Color::srgb(0.24, 0.38, 0.56), !app.trade_ui.my_locked);
            spawn_btn(
                row,
                "2. Confirm Atomic Swap",
                UiAction::TradeConfirmCommit,
                if app.trade_ui.my_locked && app.trade_ui.peer_locked {
                    Color::srgb(0.20, 0.50, 0.28)
                } else {
                    Color::srgb(0.26, 0.26, 0.30)
                },
                app.trade_ui.my_locked && app.trade_ui.peer_locked,
            );
            spawn_btn(row, "Abort Trade", UiAction::TradeAbort, Color::srgb(0.50, 0.20, 0.22), false);
        });

        col.spawn((
            Text::new("Tap your owned cards below to add/remove from offer (ownership & supply caps enforced):"),
            TextFont { font_size: 13.0, ..default() },
            TextColor(Color::srgb(0.82, 0.86, 0.94)),
        ));

        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|grid| {
            for inst in app.profile.collection.owned.iter().take(18) {
                let name = app
                    .db
                    .get(&inst.card_id)
                    .map(|c| c.name.as_str())
                    .unwrap_or(&inst.card_id);
                let offered = app.trade_ui.my_offer_serials.contains(&inst.serial);
                let label = if offered {
                    format!("[OFFERED] #{} {}", inst.card_id, name)
                } else {
                    format!("#{} {}", inst.card_id, name)
                };
                spawn_btn(
                    grid,
                    &label,
                    UiAction::TradeToggleOffer(inst.serial.clone()),
                    if offered {
                        Color::srgb(0.54, 0.38, 0.14)
                    } else {
                        Color::srgb(0.24, 0.28, 0.36)
                    },
                    offered,
                );
            }
        });
    });

    spawn_btn(
        root,
        "Back to LAN Lobby",
        UiAction::OpenLanLobby,
        Color::srgb(0.28, 0.30, 0.38),
        false,
    );
}

fn build_credits_ui(root: &mut ChildBuilder, app: &GameAppState) {
    root.spawn(Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: Val::Px(8.0),
        ..default()
    })
    .with_children(|col| {
        col.spawn((
            Text::new("CREDITS — FANTASY CARD GAME"),
            TextFont {
                font_size: 32.0,
                ..default()
            },
            TextColor(Color::srgb(0.96, 0.86, 0.52)),
        ));
        col.spawn((
            Text::new(&app.credits.studio_line),
            TextFont {
                font_size: 22.0,
                ..default()
            },
            TextColor(Color::WHITE),
        ));
        if app.form_factor == DeviceFormFactor::AndroidTv {
            col.spawn((
                Text::new(format!("Website: {}", app.credits.website_display)),
                TextFont {
                    font_size: 16.0,
                    ..default()
                },
                TextColor(Color::srgb(0.65, 0.82, 1.0)),
            ));
        } else {
            spawn_btn(
                col,
                &app.credits.website_display,
                UiAction::OpenCreditsUrl,
                Color::srgb(0.20, 0.36, 0.56),
                false,
            );
        }
        col.spawn((
            Text::new(&app.credits.license_line),
            TextFont {
                font_size: 15.0,
                ..default()
            },
            TextColor(Color::srgb(0.80, 0.84, 0.90)),
        ));
        for sec in &app.credits.sections {
            col.spawn((
                Text::new(&sec.heading),
                TextFont {
                    font_size: 16.0,
                    ..default()
                },
                TextColor(Color::srgb(0.95, 0.86, 0.55)),
            ));
            for dep in &sec.entries {
                col.spawn((
                    Text::new(format!("• {} — {}", dep.name, dep.role)),
                    TextFont {
                        font_size: 13.0,
                        ..default()
                    },
                    TextColor(Color::srgb(0.75, 0.78, 0.85)),
                ));
            }
        }
    });
    spawn_btn(
        root,
        "Back to Main Menu",
        UiAction::BackToMenu,
        Color::srgb(0.28, 0.30, 0.38),
        false,
    );
}

fn build_victory_ui(root: &mut ChildBuilder, app: &GameAppState) {
    if let Some(vs) = &app.victory_state {
        let s = &vs.stats;
        let heading = match s.outcome {
            MatchOutcome::Victory => "VICTORY!",
            MatchOutcome::Defeat => "DEFEAT",
            MatchOutcome::Draw => "DRAW",
        };
        let color = match s.outcome {
            MatchOutcome::Victory => Color::srgb(0.98, 0.86, 0.36),
            MatchOutcome::Defeat => Color::srgb(0.92, 0.38, 0.38),
            MatchOutcome::Draw => Color::srgb(0.78, 0.82, 0.90),
        };
        root.spawn(Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|col| {
            col.spawn((
                Text::new(heading),
                TextFont {
                    font_size: 40.0,
                    ..default()
                },
                TextColor(color),
            ));
            let mvp = s
                .mvp_card
                .as_ref()
                .map(|m| format!("{} ({} dmg)", m.name, m.damage_dealt))
                .unwrap_or_else(|| "None".into());
            let lines = [
                format!(
                    "Duration: {}s  |  Turns: {}",
                    s.duration_secs, s.turns_played
                ),
                format!(
                    "Damage Dealt: {}  |  Damage Taken: {}  |  Largest Hit: {}",
                    s.damage_dealt, s.damage_taken, s.largest_hit
                ),
                format!(
                    "Played: {} Lands, {} Soldiers, {} Spells",
                    s.cards_played_by_type
                        .get(&CardType::Land)
                        .copied()
                        .unwrap_or(0),
                    s.cards_played_by_type
                        .get(&CardType::Soldier)
                        .copied()
                        .unwrap_or(0),
                    s.spells_cast
                ),
                format!(
                    "Soldiers Lost: {}  |  Enemy Destroyed: {}  |  Crystal Stored/Spent: {}/{}",
                    s.soldiers_lost, s.soldiers_destroyed, s.crystals_stored, s.crystals_spent
                ),
                format!("MVP Card: {}", mvp),
                format!(
                    "XP +{}  |  Level {} -> {} ({}/{} XP)  |  Booster Timer: {:02}:{:02}/30:00",
                    s.xp_earned,
                    s.level_before,
                    s.level_after,
                    s.xp_in_level,
                    s.xp_for_next_level,
                    s.booster_timer_secs / 60,
                    s.booster_timer_secs % 60
                ),
            ];
            for line in lines {
                col.spawn((
                    Text::new(line),
                    TextFont {
                        font_size: 15.0,
                        ..default()
                    },
                    TextColor(Color::WHITE),
                ));
            }
            col.spawn(Node {
                flex_direction: FlexDirection::Row,
                margin: UiRect::top(Val::Px(10.0)),
                ..default()
            })
            .with_children(|row| {
                spawn_btn(
                    row,
                    "Rematch",
                    UiAction::VictoryButton(VictoryButton::Rematch),
                    Color::srgb(0.20, 0.46, 0.28),
                    vs.selected_button() == VictoryButton::Rematch,
                );
                spawn_btn(
                    row,
                    "Campaign",
                    UiAction::VictoryButton(VictoryButton::ContinueCampaign),
                    Color::srgb(0.24, 0.38, 0.56),
                    vs.selected_button() == VictoryButton::ContinueCampaign,
                );
                spawn_btn(
                    row,
                    "Main Menu",
                    UiAction::VictoryButton(VictoryButton::BackToMenu),
                    Color::srgb(0.32, 0.32, 0.38),
                    vs.selected_button() == VictoryButton::BackToMenu,
                );
            });
        });
    }
}

fn build_match_ui(
    root: &mut ChildBuilder,
    app: &mut GameAppState,
    asset_server: &AssetServer,
    images: &Assets<Image>,
) {
    // Support both local/Host authoritative GameState and Guest PlayerView
    let (my_life, opp_life, phase_str, my_hand, my_perms, opp_perms) =
        if app.match_mode == MatchMode::LanGuest {
            if let Some(v) = &app.lan.guest_view {
                let my_p: Vec<String> = v
                    .permanents
                    .iter()
                    .filter(|p| p.controller == PlayerId::P1)
                    .map(|p| p.card_id.clone())
                    .collect();
                let opp_p: Vec<String> = v
                    .permanents
                    .iter()
                    .filter(|p| p.controller == PlayerId::P0)
                    .map(|p| p.card_id.clone())
                    .collect();
                (
                    v.my_life,
                    v.opp_life,
                    format!(
                        "R{} {:?} (Priority: {:?})",
                        v.round, v.phase, v.priority_player
                    ),
                    v.my_hand.clone(),
                    my_p,
                    opp_p,
                )
            } else {
                root.spawn((
                    Text::new("Waiting for LAN Host state sync..."),
                    TextFont {
                        font_size: 20.0,
                        ..default()
                    },
                    TextColor(Color::WHITE),
                ));
                spawn_btn(
                    root,
                    "Back to Menu",
                    UiAction::BackToMenu,
                    Color::srgb(0.30, 0.30, 0.36),
                    false,
                );
                return;
            }
        } else if let Some(st) = &app.match_state {
            let my_p: Vec<String> = st
                .permanents
                .iter()
                .filter(|p| p.controller == PlayerId::P0)
                .map(|p| p.card_id.clone())
                .collect();
            let opp_p: Vec<String> = st
                .permanents
                .iter()
                .filter(|p| p.controller == PlayerId::P1)
                .map(|p| p.card_id.clone())
                .collect();
            (
                st.player(PlayerId::P0).life,
                st.player(PlayerId::P1).life,
                format!("R{} {:?} ({:?})", st.round, st.phase, st.time_of_day),
                st.player(PlayerId::P0).hand.clone(),
                my_p,
                opp_p,
            )
        } else {
            return;
        };

    // Preload card art handles for hand + battlefield
    let mut art_map: HashMap<String, Handle<Image>> = HashMap::new();
    for id in my_hand
        .iter()
        .chain(my_perms.iter())
        .chain(opp_perms.iter())
    {
        if let Some(h) = try_load_card_art(app, asset_server, images, id) {
            art_map.insert(id.clone(), h);
        }
    }

    // Top HUD
    root.spawn(Node {
        flex_direction: FlexDirection::Row,
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        ..default()
    })
    .with_children(|top| {
        top.spawn((
            Text::new(format!(
                "Opponent Life: {}  |  {}  |  Your Life: {}",
                opp_life, phase_str, my_life
            )),
            TextFont {
                font_size: 17.0,
                ..default()
            },
            TextColor(Color::srgb(0.96, 0.88, 0.56)),
        ));
        spawn_btn(
            top,
            if app.auto_pass {
                "Auto-Pass: ON"
            } else {
                "Auto-Pass: OFF"
            },
            UiAction::ToggleAutoPass,
            if app.auto_pass {
                Color::srgb(0.20, 0.48, 0.30)
            } else {
                Color::srgb(0.28, 0.30, 0.38)
            },
            false,
        );
        spawn_btn(
            top,
            "Concede",
            UiAction::Concede,
            Color::srgb(0.48, 0.20, 0.22),
            false,
        );
    });

    // Clear Arena-style phase indicator strip
    let (phase_now, active_now, prio_now, stack_len) = if app.match_mode == MatchMode::LanGuest {
        app.lan
            .guest_view
            .as_ref()
            .map(|v| (v.phase, v.active_player, v.priority_player, v.stack.len()))
            .unwrap_or((
                fcg_core::state::Phase::FirstBuild,
                PlayerId::P0,
                PlayerId::P0,
                0,
            ))
    } else {
        app.match_state
            .as_ref()
            .map(|st| {
                (
                    st.phase,
                    st.active_player,
                    st.priority_player,
                    st.stack.len(),
                )
            })
            .unwrap_or((
                fcg_core::state::Phase::FirstBuild,
                PlayerId::P0,
                PlayerId::P0,
                0,
            ))
    };
    let me = app.local_actor();
    let phase_name = match phase_now {
        fcg_core::state::Phase::FirstBuild => "FIRST BUILD",
        fcg_core::state::Phase::BattleDeclareAttackers => "BATTLE: ATTACKERS",
        fcg_core::state::Phase::BattleDeclareBlockers => "BATTLE: BLOCKERS",
        fcg_core::state::Phase::SecondBuild => "SECOND BUILD",
        fcg_core::state::Phase::CloseDiscard => "CLOSE / DISCARD",
        fcg_core::state::Phase::GameOver => "GAME OVER",
    };
    let phases = [
        ("Build", fcg_core::state::Phase::FirstBuild),
        ("Attack", fcg_core::state::Phase::BattleDeclareAttackers),
        ("Block", fcg_core::state::Phase::BattleDeclareBlockers),
        ("Build 2", fcg_core::state::Phase::SecondBuild),
        ("Close", fcg_core::state::Phase::CloseDiscard),
    ];
    root.spawn(Node {
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: Val::Px(4.0),
        ..default()
    })
    .with_children(|strip| {
        for (name, ph) in phases {
            let current = ph == phase_now;
            strip
                .spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(if current { 2.0 } else { 1.0 })),
                        ..default()
                    },
                    BackgroundColor(if current {
                        Color::srgb(0.62, 0.48, 0.14)
                    } else {
                        Color::srgb(0.16, 0.17, 0.22)
                    }),
                    BorderColor(if current {
                        Color::srgb(1.0, 0.88, 0.45)
                    } else {
                        Color::srgb(0.35, 0.37, 0.44)
                    }),
                ))
                .with_children(|c| {
                    c.spawn((
                        Text::new(name),
                        TextFont {
                            font_size: 13.0,
                            ..default()
                        },
                        TextColor(if current {
                            Color::WHITE
                        } else {
                            Color::srgb(0.62, 0.65, 0.72)
                        }),
                    ));
                });
        }
        strip.spawn((
            Text::new(format!(
                "  {}  |  Turn: {}  |  Priority: {}{}",
                phase_name,
                if active_now == me {
                    "Yours"
                } else {
                    "Opponent's"
                },
                if prio_now == me { "YOU" } else { "Opponent" },
                if stack_len > 0 {
                    format!("  |  Stack: {}", stack_len)
                } else {
                    String::new()
                }
            )),
            TextFont {
                font_size: 13.0,
                ..default()
            },
            TextColor(Color::srgb(0.92, 0.94, 1.0)),
        ));
    });

    // Battlefield rows
    root.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(6.0),
        ..default()
    })
    .with_children(|bf| {
        bf.spawn((
            Text::new(format!("Opponent Battlefield ({})", opp_perms.len())),
            TextFont {
                font_size: 13.0,
                ..default()
            },
            TextColor(Color::srgb(0.90, 0.65, 0.65)),
        ));
        bf.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|row| {
            for id in opp_perms.iter().take(8) {
                if let Some(c) = app.db.get(id) {
                    let pid = perm_id_for(app, id);
                    let targeted = is_targeted(app, pid);
                    row.spawn((
                        Button,
                        UiAction::PermanentClicked(pid),
                        Node {
                            padding: UiRect::all(Val::Px(5.0)),
                            margin: UiRect::all(Val::Px(2.0)),
                            border: UiRect::all(Val::Px(if targeted { 3.0 } else { 1.0 })),
                            flex_direction: FlexDirection::Column,
                            ..default()
                        },
                        BackgroundColor(faction_color(c.factions.first().copied())),
                        BorderColor(if targeted {
                            Color::srgb(1.0, 0.35, 0.30)
                        } else {
                            Color::srgb(0.5, 0.52, 0.6)
                        }),
                    ))
                    .with_children(|card_box| {
                        if let Some(h) = art_map.get(id) {
                            card_box.spawn((
                                ImageNode::new(h.clone()),
                                Node {
                                    width: Val::Px(54.0),
                                    height: Val::Px(76.0),
                                    ..default()
                                },
                            ));
                        }
                        card_box.spawn((
                            Text::new(&c.name),
                            TextFont {
                                font_size: 11.0,
                                ..default()
                            },
                            TextColor(Color::WHITE),
                        ));
                    });
                }
            }
        });

        bf.spawn((
            Text::new(format!("Your Battlefield ({})", my_perms.len())),
            TextFont {
                font_size: 13.0,
                ..default()
            },
            TextColor(Color::srgb(0.65, 0.92, 0.72)),
        ));
        bf.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|row| {
            for id in my_perms.iter().take(8) {
                if let Some(c) = app.db.get(id) {
                    let pid = perm_id_for(app, id);
                    let targeted = is_targeted(app, pid);
                    row.spawn((
                        Button,
                        UiAction::PermanentClicked(pid),
                        Node {
                            padding: UiRect::all(Val::Px(5.0)),
                            margin: UiRect::all(Val::Px(2.0)),
                            border: UiRect::all(Val::Px(if targeted { 3.0 } else { 1.0 })),
                            flex_direction: FlexDirection::Column,
                            ..default()
                        },
                        BackgroundColor(faction_color(c.factions.first().copied())),
                        BorderColor(if targeted {
                            Color::srgb(1.0, 0.35, 0.30)
                        } else {
                            Color::srgb(0.5, 0.52, 0.6)
                        }),
                    ))
                    .with_children(|card_box| {
                        if let Some(h) = art_map.get(id) {
                            card_box.spawn((
                                ImageNode::new(h.clone()),
                                Node {
                                    width: Val::Px(54.0),
                                    height: Val::Px(76.0),
                                    ..default()
                                },
                            ));
                        }
                        card_box.spawn((
                            Text::new(&c.name),
                            TextFont {
                                font_size: 11.0,
                                ..default()
                            },
                            TextColor(Color::WHITE),
                        ));
                    });
                }
            }
        });
    });

    // Hand + Controls
    root.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(6.0),
        ..default()
    })
    .with_children(|bottom| {
        bottom
            .spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|hand| {
                for (idx, id) in my_hand.iter().enumerate() {
                    if let Some(c) = app.db.get(id) {
                        let supply = app.profile.format_supply_badge(c);
                        hand.spawn((
                            Button,
                            UiAction::PlayHandCard(idx),
                            Node {
                                width: Val::Px(130.0),
                                padding: UiRect::all(Val::Px(5.0)),
                                margin: UiRect::all(Val::Px(2.0)),
                                border: UiRect::all(Val::Px(1.5)),
                                flex_direction: FlexDirection::Column,
                                ..default()
                            },
                            BackgroundColor(faction_color(c.factions.first().copied())),
                            BorderColor(Color::srgb(0.80, 0.84, 0.90)),
                        ))
                        .with_children(|card_btn| {
                            if let Some(h) = art_map.get(id) {
                                card_btn.spawn((
                                    ImageNode::new(h.clone()),
                                    Node {
                                        width: Val::Px(64.0),
                                        height: Val::Px(90.0),
                                        ..default()
                                    },
                                ));
                            }
                            card_btn.spawn((
                                Text::new(format!("({}) {}", c.cost.total(0), c.name)),
                                TextFont {
                                    font_size: 12.0,
                                    ..default()
                                },
                                TextColor(Color::WHITE),
                            ));
                            card_btn.spawn((
                                Text::new(supply),
                                TextFont {
                                    font_size: 9.5,
                                    ..default()
                                },
                                TextColor(Color::srgb(0.95, 0.90, 0.65)),
                            ));
                        });
                    }
                }
            });

        bottom
            .spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|bar| {
                spawn_btn(
                    bar,
                    "Pass Priority (Space)",
                    UiAction::PassPriority,
                    Color::srgb(0.22, 0.42, 0.56),
                    false,
                );
                spawn_btn(
                    bar,
                    "Attack All",
                    UiAction::AttackAll,
                    Color::srgb(0.56, 0.24, 0.20),
                    false,
                );
                spawn_btn(
                    bar,
                    "No Blocks",
                    UiAction::NoBlocks,
                    Color::srgb(0.34, 0.36, 0.44),
                    false,
                );
                spawn_btn(
                    bar,
                    "Main Menu",
                    UiAction::BackToMenu,
                    Color::srgb(0.26, 0.28, 0.34),
                    false,
                );
            });
    });
}

fn overlay_bundle(alpha: f32) -> impl Bundle {
    (
        UiRoot,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.02, 0.02, 0.05, alpha)),
        ZIndex(80),
    )
}

fn zoom_preview_bundle() -> impl Bundle {
    (
        UiRoot,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(16.0),
            top: Val::Px(60.0),
            width: Val::Px(250.0),
            padding: UiRect::all(Val::Px(8.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(4.0),
            border: UiRect::all(Val::Px(2.0)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.05, 0.06, 0.10, 0.94)),
        BorderColor(Color::srgb(1.0, 0.85, 0.35)),
        ZIndex(60),
    )
}

fn build_zoom_preview(
    z: &mut ChildBuilder,
    app: &mut GameAppState,
    asset_server: &AssetServer,
    images: &Assets<Image>,
    card_id: &str,
) {
    let art = try_load_card_art(app, asset_server, images, card_id);
    let Some(card) = app.db.get(card_id) else {
        return;
    };
    if let Some(h) = art {
        z.spawn((
            ImageNode::new(h),
            Node {
                width: Val::Px(230.0),
                height: Val::Px(322.0),
                ..default()
            },
        ));
    }
    let supply = app.profile.format_supply_badge(card);
    z.spawn((
        Text::new(format!(
            "#{} {} — {:?} (Cost {})",
            card.id,
            card.name,
            card.card_type,
            card.cost.total(0)
        )),
        TextFont {
            font_size: 14.0,
            ..default()
        },
        TextColor(Color::srgb(0.98, 0.90, 0.60)),
    ));
    if let (Some(a), Some(h)) = (card.attack, card.health) {
        z.spawn((
            Text::new(format!("{}/{}", a, h)),
            TextFont {
                font_size: 14.0,
                ..default()
            },
            TextColor(Color::WHITE),
        ));
    }
    z.spawn((
        Text::new(card.rules_text.clone()),
        TextFont {
            font_size: 12.0,
            ..default()
        },
        TextColor(Color::WHITE),
    ));
    z.spawn((
        Text::new(supply),
        TextFont {
            font_size: 11.0,
            ..default()
        },
        TextColor(Color::srgb(0.95, 0.90, 0.65)),
    ));
}

fn build_target_picker(o: &mut ChildBuilder, app: &GameAppState) {
    let Some(picker) = &app.picker else { return };
    o.spawn((
        Node {
            width: Val::Percent(80.0),
            max_height: Val::Percent(88.0),
            padding: UiRect::all(Val::Px(16.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            border: UiRect::all(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(Color::srgb(0.10, 0.11, 0.17)),
        BorderColor(Color::srgb(1.0, 0.85, 0.35)),
    ))
    .with_children(|panel| {
        panel.spawn((
            Text::new(picker.title.clone()),
            TextFont {
                font_size: 22.0,
                ..default()
            },
            TextColor(Color::srgb(0.98, 0.88, 0.55)),
        ));
        panel.spawn((
            Text::new(
                "Tap a target, click it, or use D-pad / arrows and A / Enter. B / Esc cancels.",
            ),
            TextFont {
                font_size: 12.0,
                ..default()
            },
            TextColor(Color::srgb(0.78, 0.82, 0.90)),
        ));
        panel
            .spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|grid| {
                for (i, opt) in picker.options.iter().enumerate() {
                    let bg = if opt.player.is_some() {
                        Color::srgb(0.50, 0.24, 0.24)
                    } else if opt.permanent.is_some() {
                        Color::srgb(0.24, 0.36, 0.54)
                    } else {
                        Color::srgb(0.28, 0.30, 0.38)
                    };
                    spawn_btn(
                        grid,
                        &opt.label,
                        UiAction::PickerChoose(i),
                        bg,
                        app.picker_focus == i,
                    );
                }
            });
        spawn_btn(
            panel,
            "Cancel",
            UiAction::PickerCancel,
            Color::srgb(0.40, 0.22, 0.24),
            false,
        );
    });
}

fn build_tutorial_overlay(o: &mut ChildBuilder, app: &GameAppState) {
    let idx = app.tutorial_step.min(TUTORIAL_STEPS.len() - 1);
    let step = &TUTORIAL_STEPS[idx];
    o.spawn((
        Node {
            width: Val::Percent(78.0),
            padding: UiRect::all(Val::Px(18.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(8.0),
            border: UiRect::all(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(Color::srgb(0.09, 0.10, 0.16)),
        BorderColor(Color::srgb(0.95, 0.82, 0.45)),
    ))
    .with_children(|panel| {
        panel.spawn((
            Text::new(format!(
                "HOW TO PLAY  ({}/{})",
                idx + 1,
                TUTORIAL_STEPS.len()
            )),
            TextFont {
                font_size: 13.0,
                ..default()
            },
            TextColor(Color::srgb(0.75, 0.80, 0.90)),
        ));
        panel.spawn((
            Text::new(step.title),
            TextFont {
                font_size: 26.0,
                ..default()
            },
            TextColor(Color::srgb(0.98, 0.88, 0.55)),
        ));
        panel.spawn((
            Text::new(step.simple),
            TextFont {
                font_size: 18.0,
                ..default()
            },
            TextColor(Color::WHITE),
        ));
        if app.show_deep_hint {
            panel.spawn((
                Text::new(format!("Deeper: {}", step.deep)),
                TextFont {
                    font_size: 14.0,
                    ..default()
                },
                TextColor(Color::srgb(0.80, 0.90, 1.0)),
            ));
        }
        panel
            .spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|row| {
                spawn_btn(
                    row,
                    "< Back",
                    UiAction::TutorialPrev,
                    Color::srgb(0.26, 0.28, 0.36),
                    false,
                );
                spawn_btn(
                    row,
                    if app.show_deep_hint {
                        "Hide Deeper Rule"
                    } else {
                        "Show Deeper Rule"
                    },
                    UiAction::TutorialToggleDeep,
                    Color::srgb(0.24, 0.36, 0.54),
                    false,
                );
                spawn_btn(
                    row,
                    if idx + 1 < TUTORIAL_STEPS.len() {
                        "Next >"
                    } else {
                        "Start Playing!"
                    },
                    UiAction::TutorialNext,
                    Color::srgb(0.20, 0.48, 0.28),
                    true,
                );
                spawn_btn(
                    row,
                    "Skip Tutorial",
                    UiAction::TutorialClose,
                    Color::srgb(0.36, 0.24, 0.26),
                    false,
                );
            });
    });
}

/// Find a permanent id for a battlefield card id (host state or guest view).
fn perm_id_for(app: &GameAppState, card_id: &str) -> u64 {
    if app.match_mode == MatchMode::LanGuest {
        return app
            .lan
            .guest_view
            .as_ref()
            .and_then(|v| v.permanents.iter().find(|p| p.card_id == card_id))
            .map(|p| p.id)
            .unwrap_or(0);
    }
    app.match_state
        .as_ref()
        .and_then(|st| st.permanents.iter().find(|p| p.card_id == card_id))
        .map(|p| p.id)
        .unwrap_or(0)
}

fn is_targeted(app: &GameAppState, pid: u64) -> bool {
    pid != 0
        && app
            .picker
            .as_ref()
            .is_some_and(|pk| pk.options.iter().any(|o| o.permanent == Some(pid)))
}
