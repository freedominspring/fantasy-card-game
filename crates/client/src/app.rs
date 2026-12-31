//! Fantasy Card Game — Bevy 0.15 + gilrs Cross-Platform Graphical Client.
//!
//! By Melodium House (https://MelodiumHouse.com) — MIT License.
//! Supports Touch, Mouse & Keyboard, Xbox/Android gamepads (gilrs and NativeActivity), and Android TV Remote
//! across Portrait Phone, Landscape Phone, Android TV, and Desktop layouts.

use crate::audio::{event_to_sfx, AudioSettings, SfxBank};
use crate::credits::{open_credits_url, CreditsData};
use crate::input::{
    GamepadButton as FcgGamepadButton, InputMode, InputRouter, RawGamepadEvent, SemanticUiAction,
};
use crate::lan_session::{apply_local_trade_commit, LanEvent, LanRuntime};
use crate::layout::{DeviceFormFactor, LayoutProfile, LayoutSpec};
use crate::polish::{
    hand_card_options, needs_picker, permanent_options, should_auto_pass, NumpadKey, TargetOption,
    TUTORIAL_STEPS,
};
use crate::profile::{PlayerProfile, BOOSTER_INTERVAL_SECS};
use crate::screens::{
    AppScreen, BoosterScreenState, CampaignScreenState, CollectionScreenState, LanLobbyUiState,
    LanTradeUiState, MatchMode, VictoryButton, VictoryScreenState,
};
use bevy::audio::{AudioPlayer, AudioSource, PlaybackSettings, Volume};
use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;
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
#[cfg(not(target_os = "android"))]
use std::path::PathBuf;
use std::time::Instant;

mod android_pad;
mod board;
mod celebration;
mod cinematics;
mod console;
mod decks;
mod lan;
mod navigation;
mod pad_settings;
mod rewards;
mod safe_area;
mod theater;

#[cfg(test)]
mod tests;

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

    let plugins = DefaultPlugins.set(WindowPlugin {
        primary_window: Some(window),
        ..default()
    });
    #[cfg(not(target_os = "android"))]
    let plugins = plugins.set(AssetPlugin {
        file_path: card_directory().to_string_lossy().into_owned(),
        ..default()
    });
    let mut game = App::new();
    game.add_plugins(plugins)
        .insert_resource(ClearColor(Color::srgb(0.08, 0.09, 0.13)))
        .insert_resource(GameAppState::new(form_factor, win_w as u32, win_h as u32))
        .add_systems(Startup, setup_scene)
        .add_systems(
            Update,
            (
                safe_area::update,
                refresh_loaded_art,
                handle_keyboard_and_gamepad_input,
                handle_text_input_for_lan_ip,
                navigation::pointer_scroll,
                handle_ui_button_clicks,
                track_card_hover,
                step_ai_lan_and_events,
                step_fx_and_auto_pass,
                rebuild_ui_when_dirty,
                navigation::render_focus,
                console::prompts,
            )
                .chain(),
        );
    android_pad::install(&mut game);
    theater::install(&mut game);
    board::install(&mut game);
    cinematics::install(&mut game);
    celebration::install(&mut game);
    #[cfg(windows)]
    game.add_systems(Update, set_windows_icons);
    game.run();
}

#[cfg(windows)]
fn windows_icon(size: f64, scale: f64) -> Result<winit::window::Icon, winit::window::BadIcon> {
    use winit::platform::windows::IconExtWindows;
    let pixels = (size * scale).round() as u32;
    winit::window::Icon::from_resource(1, Some(winit::dpi::PhysicalSize::new(pixels, pixels)))
}

// Ask Windows for the appropriate resolutions when moving between monitors.
#[cfg(windows)]
fn set_windows_icons(
    windows: NonSend<bevy::winit::WinitWindows>,
    mut created: EventReader<bevy::window::WindowCreated>,
    mut rescaled: EventReader<bevy::window::WindowScaleFactorChanged>,
) {
    use winit::platform::windows::WindowExtWindows;

    let new = created.read().map(|event| event.window);
    let resized = rescaled.read().map(|event| event.window);
    for entity in new.chain(resized) {
        let Some(window) = windows.get_window(entity) else {
            continue;
        };
        let scale = window.scale_factor();
        if let Ok(small) = windows_icon(16., scale) {
            window.set_window_icon(Some(small));
        }
        if let Ok(large) = windows_icon(32., scale) {
            window.set_taskbar_icon(Some(large));
        }
    }
}

/// Exercise core game flows without a GPU or window.
pub fn run_headless_smoke_test() {
    #[cfg(windows)]
    windows_icon(32., 1.).expect("Windows executable must contain its application icon");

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
    assert!(state.is_over(), "AI smoke match stalled");
    check_quick_match_openings(&db);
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

fn duel_ai_config(difficulty: Difficulty) -> MctsConfig {
    match difficulty {
        Difficulty::Easy => MctsConfig::for_difficulty(Difficulty::Easy),
        Difficulty::Normal => MctsConfig::deterministic(Difficulty::Normal, 25, 6),
        Difficulty::Hard => MctsConfig::deterministic(Difficulty::Hard, 60, 8),
    }
}

// The release workflow runs this on both the clean and installed Windows
// executable. This opening previously let Normal pass with three basic lands.
fn check_quick_match_openings(db: &CardDatabase) {
    for difficulty in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
        let mut rng = GameRng::new(4);
        let mut game = GameState::new(
            db,
            build_starter_deck(db, Faction::Frost),
            build_starter_deck(db, Faction::Ember),
            rng.next_u64(),
        )
        .expect("smoke decks");
        for _ in 0..8 {
            if game.active_player == PlayerId::P1 {
                break;
            }
            game.apply_action(db, Action::PassPriority)
                .expect("opening pass");
        }
        assert_eq!(game.priority_player, PlayerId::P1);
        let play = choose_action(db, &game, duel_ai_config(difficulty), &mut rng);
        assert!(
            matches!(play, Action::PlayLand { .. }),
            "{difficulty:?} skipped opening land"
        );
        game.apply_action(db, play).expect("opening land");
    }
}

/// Validation runs before the engine mutates the state. If a suggestion
/// is rejected, finish this priority window with a legal move instead of
/// silently retrying the identical position every frame.
fn apply_ai_move(db: &CardDatabase, state: &mut GameState, play: Action) {
    if let Err(error) = state.apply_action(db, play) {
        warn!("AI move rejected on turn {}: {error}", state.turn_number);
        // Discard is the only live phase in which Pass is illegal.
        let fallback = if state.phase == fcg_core::state::Phase::CloseDiscard {
            Action::DiscardCard { hand_index: 0 }
        } else {
            Action::PassPriority
        };
        if let Err(error) = state.apply_action(db, fallback) {
            error!("AI cannot advance this position: {error}");
        }
    }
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
    pad_settings: pad_settings::Editor,
    match_menu: Option<console::MatchMenu>,
    difficulty: Difficulty,
    match_mode: MatchMode,
    match_state: Option<GameState>,
    match_started_at: Option<Instant>,
    ai_rng: GameRng,
    ai_cooldown: f32,
    active_play_accum: f32,
    cinema: cinematics::Timeline,
    reduced_motion: bool,
    show_settings: bool,
    pending_sfx: Vec<String>,
    victory_state: Option<VictoryScreenState>,
    campaign_ui: CampaignScreenState,
    collection_ui: CollectionScreenState,
    booster_ui: BoosterScreenState,
    lan_ui: LanLobbyUiState,
    trade_ui: LanTradeUiState,
    lan: LanRuntime,
    #[cfg(not(target_os = "android"))]
    art_known_files: HashMap<String, String>,
    art_handles: HashMap<String, Handle<Image>>,
    status_banner: String,
    combat_report: String,
    save_error: Option<String>,
    reward_summary: String,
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
    viewport: (f32, f32),
    insets: safe_area::Insets,
    nav: navigation::FocusNav,
    trade_page: usize,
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
        let art_known_files = index_card_files(&card_directory());

        Self {
            db,
            credits,
            sfx_bank,
            audio_settings: profile.audio_settings,
            reduced_motion: profile.reduced_motion,
            save_error: profile.save_warning().map(str::to_owned),
            reward_summary: String::new(),
            profile,
            screen: AppScreen::MainMenu,
            form_factor,
            layout,
            input_router: pad_settings::load_router(),
            pad_settings: default(),
            match_menu: None,
            difficulty: Difficulty::Normal,
            match_mode: MatchMode::QuickAi(Difficulty::Normal),
            match_state: None,
            match_started_at: None,
            ai_rng: GameRng::new(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos() as u64,
            ),
            ai_cooldown: 0.0,
            active_play_accum: 0.0,
            cinema: cinematics::Timeline::default(),
            show_settings: false,
            pending_sfx: Vec::new(),
            victory_state: None,
            campaign_ui: CampaignScreenState::default(),
            collection_ui: CollectionScreenState::default(),
            booster_ui: BoosterScreenState::default(),
            lan_ui: LanLobbyUiState::default(),
            trade_ui: LanTradeUiState::default(),
            lan,
            #[cfg(not(target_os = "android"))]
            art_known_files,
            art_handles: HashMap::new(),
            combat_report: String::new(),
            status_banner: "Welcome to Fantasy Card Game | By Melodium House".into(),
            dirty: true,
            picker: None,
            picker_focus: 0,
            hovered_card: None,
            auto_pass: true,
            auto_pass_cooldown: 0.0,
            tutorial_open,
            tutorial_step: 0,
            show_deep_hint: false,
            viewport: (w as f32, h as f32),
            insets: default(),
            nav: navigation::FocusNav::default(),
            trade_page: 0,
        }
    }

    fn start_ai_match(&mut self, mode: MatchMode, opp_faction: Option<Faction>) {
        if let Err(problem) = self.profile.deck_status(&self.db) {
            self.collection_ui.status_message = format!("Fix your deck before playing. {problem}");
            self.screen = AppScreen::CollectionDeckBuilder;
            self.dirty = true;
            return;
        }
        let diff = match mode {
            MatchMode::QuickAi(d) | MatchMode::CampaignBattle { difficulty: d, .. } => d,
            _ => Difficulty::Normal,
        };
        self.difficulty = diff;
        self.match_mode = mode;
        let seed = self.ai_rng.next_u64();
        let d0 = self.profile.active_deck.clone();
        let opp_f = opp_faction.unwrap_or(match seed % 5 {
            0 => Faction::Verdant,
            1 => Faction::Frost,
            2 => Faction::Shadow,
            3 => Faction::Ember,
            _ => Faction::Dawn,
        });
        let d1 = match mode {
            MatchMode::CampaignBattle {
                chapter, is_boss, ..
            } => fcg_ai::build_campaign_opponent_deck(&self.db, chapter, is_boss),
            _ => build_starter_deck(&self.db, opp_f),
        };
        let state = GameState::new(&self.db, d0, d1, seed).expect("valid match state");
        self.match_state = Some(state);
        self.match_menu = None;
        self.ai_cooldown = 0.25;
        self.auto_pass_cooldown = 0.5;
        self.active_play_accum = 0.;
        self.profile.play_timer.current_match_secs = 0;
        self.cinema.clear();
        self.combat_report.clear();
        self.match_started_at = Some(Instant::now());
        self.picker = None;
        self.profile.play_timer.record_action();
        self.victory_state = None;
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
                    format!("Campaign Chapter {} | Battle {}", chapter, battle + 1)
                }
            }
            _ => format!("Quick Match vs. {:?} AI ({:?})", diff, opp_f),
        };
        self.dirty = true;
    }

    fn start_lan_host_match(&mut self, guest_deck: Vec<String>) {
        let seed = self.ai_rng.next_u64();
        if let Err(error) = self.profile.deck_status(&self.db) {
            self.leave_lan(format!("Edit your deck before playing. {error}"));
            return;
        }
        if let Err(error) = fcg_core::deck::validate_deck(&self.db, &guest_deck) {
            self.leave_lan(format!("Guest deck rejected. {error}"));
            return;
        }
        let state = GameState::new(&self.db, self.profile.active_deck.clone(), guest_deck, seed)
            .expect("validated decks");
        self.lan.sync_host_state(&self.db, &state);
        self.match_mode = MatchMode::LanHost;
        self.match_state = Some(state);
        self.match_menu = None;
        self.ai_cooldown = 0.25;
        self.auto_pass_cooldown = 0.5;
        self.active_play_accum = 0.;
        self.profile.play_timer.current_match_secs = 0;
        self.cinema.clear();
        self.combat_report.clear();
        self.match_started_at = Some(Instant::now());
        self.picker = None;
        self.profile.play_timer.record_action();
        self.victory_state = None;
        self.pending_sfx.push("turn_start".into());
        self.screen = AppScreen::Match;
        self.status_banner = format!(
            "LAN Match (Host) vs. {}",
            self.lan.peer_name.as_deref().unwrap_or("Guest")
        );
        self.dirty = true;
    }

    fn finish_match(&mut self, conceded_early: bool) {
        if self.screen != AppScreen::Match
            || self.match_state.as_ref().is_none_or(|st| !st.is_over())
        {
            return;
        }
        self.picker = None;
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
            let prog = self.award_match_rewards(won, state.round, conceded_early);
            let stats = MatchStats::compute(
                &self.db,
                self.match_state.as_ref().unwrap(),
                local_player,
                secs,
                prog,
            );
            self.record_quest_progress(&stats, conceded_early);
            let end_sfx = match stats.outcome {
                MatchOutcome::Victory => "victory_fanfare",
                MatchOutcome::Defeat => "defeat_sting",
                MatchOutcome::Draw => "draw_chime",
            };
            self.pending_sfx.insert(0, end_sfx.into());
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
        // Even with reduced motion, never auto-pass a response on the same
        // frame that produced it.
        self.auto_pass_cooldown = 0.5;
        if let Some(state) = &mut self.match_state {
            let evs = state.drain_events();
            let hits = state.player_hits.clone();
            let mut combat_loss = false;
            for ev in evs {
                if matches!(ev, GameEvent::MatchEnded { .. }) {
                    continue;
                }
                let faction = infer_faction(&self.db, &ev);
                self.pending_sfx
                    .push(event_to_sfx(&ev, faction).to_string());
                // Player damage and its adjacent life change have a single,
                // source-aware animation. Retain both original sound events.
                if !hits.is_empty()
                    && matches!(
                        ev,
                        GameEvent::DamageDealt {
                            target_player: Some(_),
                            is_combat: true,
                            ..
                        }
                    )
                {
                    combat_loss = true;
                    continue;
                }
                if std::mem::take(&mut combat_loss) && matches!(ev, GameEvent::LifeChanged { .. }) {
                    continue;
                }
                cinematics::enqueue(self, &ev);
            }
            cinematics::player_hits(self, &hits);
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

#[derive(Component, Clone, Debug)]
enum UiAction {
    Pad(pad_settings::Action),
    Menu(console::MenuAction),
    AllLegalMoves,
    TradePage(isize),
    InspectCard(String),
    CloseInspect,
    // Main Menu & Navigation
    OpenCampaign,
    OpenQuests,
    ReplaceQuest(usize),
    ClaimQuests,
    StartMatch(Difficulty),
    OpenLanLobby,
    OpenCollection,
    OpenBoosters,
    OpenCredits,
    OpenCreditsUrl,
    BackToMenu,
    ToggleSettings,
    ToggleMotion,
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
    ToggleDeckOnly,
    Deck(decks::DeckAction),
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

fn handle_text_input_for_lan_ip(
    mut key_evr: EventReader<KeyboardInput>,
    mut app: ResMut<GameAppState>,
) {
    if decks::editing_name(&app) {
        for event in key_evr.read() {
            decks::type_name(&mut app, event);
        }
        return;
    }
    if app.screen != AppScreen::LanLobby || app.tutorial_open {
        key_evr.clear();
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

const ANDROID_KEYCODE_BACK: u32 = 4;

// winit 0.30 maps Android D-pad directions to arrows. For unmapped buttons
// it preserves the Android key code from android/keycodes.h, not the scan code.
fn android_button(key: KeyCode) -> Option<FcgGamepadButton> {
    use bevy::input::keyboard::NativeKeyCode;
    let KeyCode::Unidentified(NativeKeyCode::Android(code)) = key else {
        return None;
    };
    Some(match code {
        23 | 96 => FcgGamepadButton::South, // DPAD_CENTER or BUTTON_A
        ANDROID_KEYCODE_BACK | 97 => FcgGamepadButton::East, // BACK or BUTTON_B
        99 => FcgGamepadButton::West,
        100 => FcgGamepadButton::North,
        102 => FcgGamepadButton::LeftBumper,
        103 => FcgGamepadButton::RightBumper,
        104 => FcgGamepadButton::LeftTrigger,
        105 => FcgGamepadButton::RightTrigger,
        106 => FcgGamepadButton::LeftStickPress,
        107 => FcgGamepadButton::RightStickPress,
        108 => FcgGamepadButton::Start,
        109 => FcgGamepadButton::SelectView,
        _ => return None,
    })
}

fn handle_keyboard_and_gamepad_input(
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<(Entity, &Gamepad)>,
    time: Res<Time>,
    windows: Query<&Window>,
    mut app: ResMut<GameAppState>,
    tree: navigation::UiTree,
) {
    console::sync_connections(&mut app, &gamepads);
    if !windows.is_empty() && !windows.iter().any(|w| w.focused) {
        return;
    }
    let mut actions: Vec<SemanticUiAction> = Vec::new();

    // Letters, spaces and backspace belong to the active deck name editor.
    if decks::editing_name(&app)
        && keys.get_just_pressed().any(|key| {
            matches!(
                key,
                KeyCode::KeyW
                    | KeyCode::KeyA
                    | KeyCode::KeyS
                    | KeyCode::KeyD
                    | KeyCode::KeyI
                    | KeyCode::KeyN
                    | KeyCode::KeyT
                    | KeyCode::KeyF
                    | KeyCode::KeyL
                    | KeyCode::KeyM
                    | KeyCode::Space
                    | KeyCode::Backspace
            )
        })
    {
        return;
    }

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
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
        app.input_router.mode = InputMode::MouseKeyboard;
        actions.push(SemanticUiAction::Confirm);
    }
    if keys.just_pressed(KeyCode::Tab) {
        app.input_router.mode = InputMode::MouseKeyboard;
        // Tab moves exactly one control; bumpers jump across groups.
        let controls = tree.controls(&app);
        if let Some(i) = navigation::selected(&mut app, &controls) {
            let back = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
            let next = if back {
                (i + controls.len() - 1) % controls.len()
            } else {
                (i + 1) % controls.len()
            };
            app.nav.key = Some(controls[next].key.clone());
            app.nav.follow = true;
            app.nav.visible = true;
            navigation::selected(&mut app, &controls);
            if let UiAction::PickerChoose(p) = controls[next].action {
                app.picker_focus = p;
            }
        }
    }
    let shortcuts = [
        (KeyCode::KeyI, SemanticUiAction::Inspect),
        (KeyCode::KeyN, SemanticUiAction::NoBlocks),
        (KeyCode::KeyT, SemanticUiAction::AttackAll),
        (KeyCode::KeyF, SemanticUiAction::ToggleFullControl),
        (KeyCode::KeyL, SemanticUiAction::Target),
        (KeyCode::PageUp, SemanticUiAction::ScrollHandLeft),
        (KeyCode::PageDown, SemanticUiAction::ScrollHandRight),
        (KeyCode::Backspace, SemanticUiAction::Back),
        (KeyCode::BrowserBack, SemanticUiAction::Back),
    ];
    for (key, semantic) in shortcuts {
        if key == KeyCode::Backspace && app.screen == AppScreen::LanLobby && !app.tutorial_open {
            continue;
        }
        if keys.just_pressed(key) {
            app.input_router.mode = InputMode::MouseKeyboard;
            actions.push(semantic);
        }
    }
    if app.screen == AppScreen::Match {
        let digits = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
        ];
        for (i, key) in digits.into_iter().enumerate() {
            if keys.just_pressed(key) {
                app.input_router.mode = InputMode::MouseKeyboard;
                actions.push(SemanticUiAction::SelectHandSlot(i));
            }
        }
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
        app.save_audio();
        app.dirty = true;
    }

    // Android TV remotes can report ordinary arrow keys. The system keys
    // stay independent of the remappable physical controller buttons.
    if cfg!(target_os = "android")
        && keys.get_just_pressed().any(|k| {
            matches!(
                k,
                KeyCode::ArrowLeft
                    | KeyCode::ArrowRight
                    | KeyCode::ArrowUp
                    | KeyCode::ArrowDown
                    | KeyCode::Enter
            )
        })
    {
        app.input_router.mode = InputMode::Gamepad;
    }
    for key in keys.get_just_pressed().copied() {
        // An edge gesture can send system Back while the player taps Pass.
        // Close the active overlay or focus Menu, leaving the match connected.
        if app.form_factor == DeviceFormFactor::Handheld
            && app.screen == AppScreen::Match
            && key
                == KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Android(
                    ANDROID_KEYCODE_BACK,
                ))
        {
            navigation::system_back(&mut app, &tree);
            return;
        }
        let Some(button) = android_button(key) else {
            continue;
        };
        if matches!(
            key,
            KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Android(4 | 23))
        ) {
            app.input_router.mode = InputMode::Gamepad;
            actions.push(if button == FcgGamepadButton::East {
                SemanticUiAction::Back
            } else {
                SemanticUiAction::Select
            });
            continue;
        }
        if pad_settings::capture(&mut app, button) {
            return;
        }
        if let Some(action) = app
            .input_router
            .handle_gamepad(RawGamepadEvent::ButtonPressed(button))
        {
            actions.push(action);
        }
    }

    // Standard Bevy gamepads, including the Android input bridge.
    for (_, gp) in &gamepads {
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
            (GamepadButton::LeftTrigger2, FcgGamepadButton::LeftTrigger),
            (GamepadButton::RightTrigger2, FcgGamepadButton::RightTrigger),
            (GamepadButton::Select, FcgGamepadButton::SelectView),
            (GamepadButton::LeftThumb, FcgGamepadButton::LeftStickPress),
            (GamepadButton::RightThumb, FcgGamepadButton::RightStickPress),
        ];
        for (bevy_btn, fcg_btn) in checks {
            if gp.just_pressed(bevy_btn) {
                if pad_settings::capture(&mut app, fcg_btn) {
                    return;
                }
                if let Some(a) = app
                    .input_router
                    .handle_gamepad(RawGamepadEvent::ButtonPressed(fcg_btn))
                {
                    actions.push(a);
                }
            }
        }
    }

    if let Some(direction) = navigation::stick_input(&mut app, &gamepads, time.delta_secs()) {
        if actions.is_empty() {
            actions.push(direction);
        }
    }
    if actions.is_empty() {
        return;
    }
    let controls = tree.controls(&app);
    for action in actions {
        navigation::handle(&mut app, action, &controls);
        if !app.nav.pending.is_empty() {
            break;
        }
    }
}

fn apply_local_player_action(app: &mut GameAppState, desired: Action) {
    if app.screen != AppScreen::Match {
        return;
    }
    if app.match_mode == MatchMode::LanGuest {
        let seq = app.lan.guest_view.as_ref().map(|v| v.last_seq).unwrap_or(0);
        if let Err(e) = app.lan.send(&NetMessage::SubmitAction {
            expected_seq: seq,
            action: desired,
        }) {
            app.status_banner = e;
        } else {
            app.profile.play_timer.record_action();
            // Wait for the host's next view before choosing another move.
            if let Some(view) = &mut app.lan.guest_view {
                view.legal_actions.clear();
            }
        }
        app.dirty = true;
        return;
    }

    let app_ref = &mut *app;
    if let Some(st) = &mut app_ref.match_state {
        let conceding = desired == Action::Concede;
        if conceding && !st.is_over() {
            st.priority_player = PlayerId::P0;
        }
        let early = conceding && st.round < 3;
        if st.priority_player != PlayerId::P0 || st.is_over() {
            return;
        }
        match st.apply_action(&app_ref.db, desired) {
            Ok(()) => {
                app.profile.play_timer.record_action();
                app.drain_engine_events();
                if app.match_mode == MatchMode::LanHost {
                    let app_ref = &mut *app;
                    if let Some(state_ref) = &app_ref.match_state {
                        app_ref.lan.sync_host_state(&app_ref.db, state_ref);
                    }
                }
                if app.match_state.as_ref().is_some_and(|s| s.is_over()) {
                    app.finish_match(early);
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
        if app.match_state.as_ref().is_some_and(|st| {
            st.priority_player == actor
                && st.phase == fcg_core::state::Phase::CloseDiscard
                && st.legal_actions(&app.db).contains(&Action::DiscardCard {
                    hand_index: hand_idx,
                })
        }) {
            apply_local_player_action(
                app,
                Action::DiscardCard {
                    hand_index: hand_idx,
                },
            );
            return;
        }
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

    let Some(view) = app.lan.guest_view.as_ref() else {
        return;
    };
    if view.priority_player == view.viewer
        && view.result.is_none()
        && view.legal_actions.contains(&Action::DiscardCard {
            hand_index: hand_idx,
        })
    {
        apply_local_player_action(
            app,
            Action::DiscardCard {
                hand_index: hand_idx,
            },
        );
        return;
    }
    let options = crate::polish::guest_hand_card_options(view, hand_idx);
    let name = view
        .my_hand
        .get(hand_idx)
        .and_then(|id| app.db.get(id))
        .map(|c| c.name.clone())
        .unwrap_or_else(|| "Card".into());
    if options.is_empty() {
        app.status_banner = "That card can't be played right now.".into();
        app.dirty = true;
        return;
    }
    if needs_picker(&options) {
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
}

fn permanent_clicked(app: &mut GameAppState, pid: u64) {
    // Clicking a permanently displayed target selects that exact permanent.
    if let Some(picker) = &app.picker {
        let matches: Vec<usize> = picker
            .options
            .iter()
            .enumerate()
            .filter(|(_, o)| {
                matches!(
                    crate::polish::action_target(&o.action),
                    Some(TargetChoice::Permanent(id)) if *id == pid
                ) || matches!(o.action, Action::EquipGear { soldier_id, .. } if soldier_id == pid)
            })
            .map(|(i, _)| i)
            .collect();
        if matches.len() == 1 {
            picker_choose(app, matches[0]);
        } else if let Some(&i) = matches.first() {
            app.picker_focus = i;
            app.nav.key = Some(format!("{:?}#0", UiAction::PickerChoose(i)));
            app.dirty = true;
        } else {
            app.status_banner = "That permanent is not a legal target.".into();
            app.dirty = true;
        }
        return;
    }
    let actor = app.local_actor();
    let options = if app.match_mode == MatchMode::LanGuest {
        app.lan
            .guest_view
            .as_ref()
            .map(|v| crate::polish::guest_permanent_options(v, pid))
            .unwrap_or_default()
    } else {
        app.match_state
            .as_ref()
            .map(|st| permanent_options(&app.db, st, actor, pid))
            .unwrap_or_default()
    };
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
            if app.match_mode == MatchMode::LanGuest
                && !app
                    .lan
                    .guest_view
                    .as_ref()
                    .is_some_and(|v| crate::polish::guest_action_is_legal(v, &opt.action))
            {
                app.status_banner = "That target is no longer legal.".into();
            } else {
                apply_local_player_action(app, opt.action.clone());
            }
        }
    }
    app.dirty = true;
}

fn open_all_legal_moves(app: &mut GameAppState) {
    let actor = app.local_actor();
    let options = if app.match_mode == MatchMode::LanGuest {
        app.lan
            .guest_view
            .as_ref()
            .map(|v| {
                let legal = if v.priority_player == actor && v.result.is_none() {
                    v.legal_actions.clone()
                } else {
                    Vec::new()
                };
                crate::polish::all_move_options(&app.db, &v.permanents, &v.my_hand, actor, legal)
            })
            .unwrap_or_default()
    } else {
        app.match_state
            .as_ref()
            .map(|st| {
                let legal = if st.priority_player == actor && !st.is_over() {
                    st.legal_actions(&app.db)
                } else {
                    Vec::new()
                };
                crate::polish::all_move_options(
                    &app.db,
                    &st.permanents,
                    &st.player(actor).hand,
                    actor,
                    legal,
                )
            })
            .unwrap_or_default()
    };
    if options.is_empty() {
        app.status_banner = "No legal moves right now.".into();
    } else {
        app.picker = Some(TargetPickerState {
            title: "Choose a legal move".into(),
            options,
        });
        app.picker_focus = 0;
    }
    app.dirty = true;
}

fn tutorial_close(app: &mut GameAppState) {
    app.tutorial_open = false;
    if !app.profile.tutorial_seen {
        app.profile.tutorial_seen = true;
        app.profile.quests.refresh();
        app.persist();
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
                    "Connecting to {}:{} | verifying version...",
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

/// Track mouse hover / touch-hold over card buttons to show the zoom preview.
fn track_card_hover(
    interactions: Query<(&Interaction, &UiAction), Changed<Interaction>>,
    mut app: ResMut<GameAppState>,
) {
    if app.nav.inspecting || app.controller_mode() || app.match_menu.is_some() {
        return;
    }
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

/// Preserve presentation time without changing legal actions or the simulation.
fn step_fx_and_auto_pass(time: Res<Time>, windows: Query<&Window>, mut app: ResMut<GameAppState>) {
    let dt = time.delta_secs();
    if !app.reduced_motion && app.cinema.busy() {
        return;
    }
    if app.screen == AppScreen::Match
        && app.match_menu.is_none()
        && app.auto_pass
        && app.picker.is_none()
        && !app.nav.inspecting
        && !app.tutorial_open
        && (windows.is_empty() || windows.iter().any(|window| window.focused))
    {
        app.auto_pass_cooldown -= dt;
        if app.auto_pass_cooldown <= 0.0 {
            // Generating all legal targets can be expensive on large boards.
            // The timer is reset by any new move or incoming LAN view.
            app.auto_pass_cooldown = 0.35;
            let actor = app.local_actor();
            let pass = if app.match_mode == MatchMode::LanGuest {
                app.lan
                    .guest_view
                    .as_ref()
                    .is_some_and(fcg_net::PlayerView::can_auto_pass)
            } else {
                app.match_state
                    .as_ref()
                    .is_some_and(|st| should_auto_pass(&app.db, st, actor, true))
            };
            if pass {
                let idle = app.profile.play_timer.idle_secs;
                apply_local_player_action(&mut app, Action::PassPriority);
                if app.screen == AppScreen::Match {
                    app.profile.play_timer.idle_secs = idle;
                }
            }
        }
    }
}

fn handle_ui_button_clicks(
    mut interactions: Query<(&Interaction, &UiAction), Changed<Interaction>>,
    mut app: ResMut<GameAppState>,
    mut exit_writer: EventWriter<AppExit>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    drag: Option<Res<board::Drag>>,
) {
    let queued = std::mem::take(&mut app.nav.pending);
    let mut pending: Vec<(UiAction, bool)> = queued.into_iter().map(|a| (a, false)).collect();
    for (interaction, action) in &mut interactions {
        if *interaction == Interaction::Pressed {
            if drag.is_some() && matches!(action, UiAction::PlayHandCard(_)) {
                continue;
            }
            pending.push((action.clone(), true));
        }
    }
    for (action, pointer) in pending {
        if pointer {
            let used_mouse = mouse
                .as_ref()
                .is_some_and(|m| m.just_pressed(MouseButton::Left) || m.pressed(MouseButton::Left));
            app.input_router.mode = if used_mouse {
                InputMode::MouseKeyboard
            } else {
                InputMode::Touch
            };
            app.nav.visible = false;
        }
        let inspect_control = matches!(action, UiAction::CloseInspect);
        if !inspect_control && !navigation::allowed(&app, &action) {
            // A pointer click on a highlighted battlefield card can pick that target.
            let board_target = matches!(action, UiAction::PermanentClicked(_))
                && !app.tutorial_open
                && app.picker.is_some();
            if !board_target {
                continue;
            }
        }
        if !matches!(action, UiAction::Deck(_)) {
            app.collection_ui.confirmation = None;
        }
        if !pointer
            && app.controller_mode()
            && !matches!(action, UiAction::PassPriority | UiAction::PlayHandCard(_))
        {
            app.pending_sfx.push("ui_click".into());
        }
        let action = &action;
        match action.clone() {
            UiAction::Pad(action) => pad_settings::handle(&mut app, action),
            UiAction::Menu(action) => console::menu_action(&mut app, action),
            UiAction::AllLegalMoves => open_all_legal_moves(&mut app),
            UiAction::TradePage(delta) => {
                let max_page = app.profile.collection.owned.len().saturating_sub(1) / 18;
                app.trade_page = ((app.trade_page as isize + delta).max(0) as usize).min(max_page);
                app.dirty = true;
            }
            UiAction::InspectCard(id) => {
                if app.nav.inspecting && app.hovered_card.as_deref() == Some(id.as_str()) {
                    app.hovered_card = None;
                    app.nav.inspecting = false;
                } else {
                    app.hovered_card = Some(id);
                    app.nav.inspecting = true;
                }
                app.dirty = true;
            }
            UiAction::CloseInspect => {
                app.hovered_card = None;
                app.nav.inspecting = false;
                app.dirty = true;
            }
            UiAction::OpenQuests => {
                app.screen = AppScreen::Quests;
                if app.profile.quests.refresh() {
                    app.persist();
                }
                app.dirty = true;
            }
            UiAction::ReplaceQuest(i) => {
                if app.profile.quests.replace(i) {
                    app.persist();
                    app.dirty = true;
                }
            }
            UiAction::ClaimQuests => app.claim_quests(),
            UiAction::OpenCampaign => {
                app.screen = AppScreen::Campaign;
                app.dirty = true;
            }
            UiAction::StartMatch(diff) => {
                app.start_ai_match(MatchMode::QuickAi(diff), None);
            }
            UiAction::OpenLanLobby if app.screen == AppScreen::LanTrade => {
                if !app.trade_ui.my_confirmed {
                    app.abort_trade("Trade cancelled by player.".into());
                }
            }
            UiAction::OpenLanLobby => {
                app.screen = AppScreen::LanLobby;
                app.dirty = true;
            }
            UiAction::OpenCollection => {
                app.collection_ui.panel = crate::screens::DeckPanel::Collection;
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
            UiAction::BackToMenu if app.screen == AppScreen::Match => {
                console::open_match_menu(&mut app, console::MatchMenu::Options);
            }
            UiAction::BackToMenu if decks::back(&mut app) => {}
            UiAction::BackToMenu => {
                if app.lan.is_connecting_or_connected() || app.lan.is_host {
                    app.leave_lan("Disconnected from LAN session.".into());
                }
                app.screen = AppScreen::MainMenu;
                app.show_settings = false;
                app.cinema.clear();
                app.picker = None;
                app.dirty = true;
            }
            UiAction::ToggleSettings => {
                app.show_settings = !app.show_settings;
                app.nav.key = None;
                app.dirty = true;
            }
            UiAction::ToggleMotion => {
                app.reduced_motion = !app.reduced_motion;
                app.profile.reduced_motion = app.reduced_motion;
                app.persist();
                app.dirty = true;
            }
            UiAction::ToggleMute => {
                app.audio_settings.muted = !app.audio_settings.muted;
                app.save_audio();
                app.dirty = true;
            }
            UiAction::AdjustMaster(d) => {
                app.audio_settings.master_volume =
                    (app.audio_settings.master_volume + d).clamp(0.0, 1.0);
                app.save_audio();
                app.dirty = true;
            }
            UiAction::AdjustSfx(d) => {
                app.audio_settings.sfx_volume = (app.audio_settings.sfx_volume + d).clamp(0.0, 1.0);
                app.save_audio();
                app.dirty = true;
            }
            UiAction::AdjustMusic(d) => {
                app.audio_settings.music_volume =
                    (app.audio_settings.music_volume + d).clamp(0.0, 1.0);
                app.save_audio();
                app.dirty = true;
            }
            UiAction::CycleLayoutPreview => {
                let next = match app.layout.profile {
                    LayoutProfile::PortraitPhone => (900, 430, DeviceFormFactor::Handheld),
                    LayoutProfile::LandscapePhone => (1280, 720, DeviceFormFactor::AndroidTv),
                    LayoutProfile::AndroidTv => (430, 900, DeviceFormFactor::Handheld),
                };
                // Preview visual settings only. Never switch a phone's Back
                // semantics or disable its gesture margins in the next match.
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
                app.collection_ui.status_message.clear();
                app.collection_ui.filter_faction = f;
                app.collection_ui.page = 0;
                app.dirty = true;
            }
            UiAction::ToggleDeckOnly => {
                app.collection_ui.status_message.clear();
                app.collection_ui.deck_only = !app.collection_ui.deck_only;
                app.collection_ui.page = 0;
                app.dirty = true;
            }
            UiAction::Deck(action) => decks::handle(&mut app, action),
            UiAction::ToggleOwnedOnly => {
                app.collection_ui.status_message.clear();
                app.collection_ui.owned_only = !app.collection_ui.owned_only;
                app.collection_ui.page = 0;
                app.dirty = true;
            }
            UiAction::CollectionPage(delta) => {
                app.collection_ui.status_message.clear();
                let next = (app.collection_ui.page as isize + delta).max(0) as usize;
                app.collection_ui.page = next;
                app.dirty = true;
            }
            UiAction::SelectCard(id) => {
                app.collection_ui.status_message.clear();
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
                    if app.profile.deck_count(&id) == 0 {
                        app.collection_ui.locked_ids.remove(&id);
                    }
                    app.collection_ui.status_message = format!("Removed #{} from active deck.", id);
                } else if app.profile.deck_count(&id) > 0 {
                    app.collection_ui.status_message = "Could not save deck. Card kept.".into();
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
                        app.booster_ui.status_message = if cards.is_empty() {
                            "Set complete. Earned 250 XP and 50 cosmetic shards.".into()
                        } else {
                            format!(
                                "Opened {} cards. Collection and supply updated.",
                                cards.len()
                            )
                        };
                        app.booster_ui.last_opened_cards = cards;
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
                            "Hosting on {}:{} (v{}) | advertising on local Wi-Fi...",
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
                                "Connecting to {} ({}) | verifying version...",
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
                            "Connecting to {}:{} | verifying version...",
                            ip, MATCH_TCP_PORT
                        );
                    }
                    Err(e) => app.lan_ui.status_banner = e,
                }
                app.dirty = true;
            }
            UiAction::LanDisconnect => app.leave_lan("Disconnected from LAN session.".into()),
            UiAction::LanStartDuel => app.invite_or_join_duel(),
            UiAction::LanOpenTrade => app.open_trade(),
            UiAction::TradeToggleOffer(serial) => app.toggle_trade_offer(serial),
            UiAction::TradeLockOffer => app.lock_offer(),
            UiAction::TradeConfirmCommit => app.confirm_trade(),
            UiAction::TradeAbort => {
                if !app.trade_ui.my_confirmed {
                    app.abort_trade("Trade cancelled by player.".into());
                }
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
            UiAction::AttackAll if app.match_mode == MatchMode::LanGuest => {
                let attack = app.lan.guest_view.as_ref().and_then(|v| {
                    if v.priority_player != v.viewer || v.result.is_some() {
                        return None;
                    }
                    v.legal_actions
                        .iter()
                        .find(|a| matches!(a, Action::DeclareAttackers { attackers } if !attackers.is_empty()))
                        .cloned()
                });
                // The engine enumerates the full alpha strike before any subset.
                if let Some(a) = attack {
                    apply_local_player_action(&mut app, a);
                } else {
                    app.status_banner = "No legal attackers right now.".into();
                    app.dirty = true;
                }
            }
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
                let must_discard = if app.match_mode == MatchMode::LanGuest {
                    app.lan.guest_view.as_ref().is_some_and(|v| {
                        v.priority_player == v.viewer
                            && v.phase == fcg_core::state::Phase::CloseDiscard
                    })
                } else {
                    app.match_state.as_ref().is_some_and(|s| {
                        s.priority_player == app.local_actor()
                            && s.phase == fcg_core::state::Phase::CloseDiscard
                    })
                };
                if must_discard {
                    open_all_legal_moves(&mut app);
                } else {
                    apply_local_player_action(&mut app, Action::PassPriority);
                }
            }
            UiAction::Concede => console::open_match_menu(&mut app, console::MatchMenu::Concede),
            UiAction::VictoryButton(btn) => match btn {
                VictoryButton::Rematch
                    if matches!(app.match_mode, MatchMode::LanHost | MatchMode::LanGuest) =>
                {
                    app.screen = AppScreen::LanLobby;
                    app.lan_ui.status_banner =
                        "Back in the lobby. The host can invite another duel or open a trade."
                            .into();
                    app.dirty = true;
                }
                VictoryButton::Rematch => {
                    let mode = app
                        .victory_state
                        .as_ref()
                        .map(|v| v.mode)
                        .unwrap_or(MatchMode::QuickAi(app.difficulty));
                    app.start_ai_match(mode, None);
                }
                VictoryButton::ContinueCampaign => {
                    app.lan.disconnect();
                    app.screen = AppScreen::Campaign;
                    app.dirty = true;
                }
                VictoryButton::BackToMenu => {
                    app.lan.disconnect();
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
    windows: Query<&Window>,
    mut app: ResMut<GameAppState>,
) {
    let dt = time.delta_secs();

    if let Some(vs) = &mut app.victory_state {
        vs.celebration_elapsed_secs += dt;
    }

    // A backgrounded window or a waiting LAN guest must not accrue play time.
    if app.screen == AppScreen::Match
        && app.match_menu.is_none()
        && windows.iter().any(|w| w.focused)
        && (app.match_mode != MatchMode::LanGuest || app.lan.guest_view.is_some())
    {
        app.active_play_accum += dt;
        if app.active_play_accum >= 1.0 {
            let whole = app.active_play_accum as u64;
            app.active_play_accum -= whole as f32;
            let old = app.profile.play_timer.idle_secs;
            app.profile.play_timer.tick_active(whole);
            let new = app.profile.play_timer.idle_secs;
            if [90, 120].iter().any(|&t| old < t && new >= t) {
                app.dirty = true;
            }
        }
    }

    if matches!(app.screen, AppScreen::LanLobby | AppScreen::LanTrade)
        || (app.screen == AppScreen::Match
            && matches!(app.match_mode, MatchMode::LanHost | MatchMode::LanGuest))
    {
        app.poll_lan();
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

    // Let the player see the impact of each move before the next automated action.
    if app.screen == AppScreen::Match
        && app.match_menu.is_none()
        && (app.reduced_motion || !app.cinema.busy())
        && !matches!(app.match_mode, MatchMode::LanHost | MatchMode::LanGuest)
    {
        app.ai_cooldown -= dt;
        if app.ai_cooldown <= 0.0 {
            let app = &mut *app;
            if let Some(st) = app
                .match_state
                .as_mut()
                .filter(|s| !s.is_over() && s.priority_player == PlayerId::P1)
            {
                let cfg = duel_ai_config(app.difficulty);
                let play = choose_action(&app.db, st, cfg, &mut app.ai_rng);
                apply_ai_move(&app.db, st, play);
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

/// Resolve one directory for both discovery and the Bevy filesystem reader.
/// A portable build must also work when launched outside its install folder.
#[cfg(not(target_os = "android"))]
fn card_directory() -> PathBuf {
    let local = std::env::current_dir().unwrap_or_default();
    if let Some(path) = std::env::var_os("FCG_ART_DIR") {
        return local.join(path);
    }
    if let Ok(exe) = std::env::current_exe() {
        let bundled = exe.with_file_name("assets").join("cards");
        if bundled.is_dir() {
            return bundled;
        }
    }
    local.join("assets/cards")
}

#[cfg(not(target_os = "android"))]
fn index_card_files(dir: &std::path::Path) -> HashMap<String, String> {
    let mut files = HashMap::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for file in entries.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let id = name.split(['.', '-']).next().unwrap_or_default();
            if id.len() == 4
                && id.bytes().all(|b| b.is_ascii_digit())
                && (name.ends_with(".webp") || name.ends_with(".png"))
            {
                if name == format!("{id}.webp") {
                    files.insert(id.to_owned(), name);
                } else {
                    files.entry(id.to_owned()).or_insert(name);
                }
            }
        }
    }
    files
}

fn refresh_loaded_art(mut events: EventReader<AssetEvent<Image>>, mut app: ResMut<GameAppState>) {
    for event in events.read() {
        if let AssetEvent::Added { id } = event {
            if app.art_handles.values().any(|h| h.id() == *id) {
                app.dirty = true;
            }
        }
    }
}

fn try_load_card_art(
    app: &mut GameAppState,
    server: &AssetServer,
    images: &Assets<Image>,
    id: &str,
) -> Option<Handle<Image>> {
    // Only known card definitions may become asset paths, including LAN snapshots.
    app.db.get(id)?;
    if !app.art_handles.contains_key(id) {
        #[cfg(target_os = "android")]
        let path = format!("cards/{id}.webp");
        #[cfg(not(target_os = "android"))]
        let path = app.art_known_files.get(id)?.clone();
        // Bound the decoded texture cache on phones when browsing a whole set.
        if app.art_handles.len() >= 96 {
            app.art_handles.retain(|_, h| images.get(h).is_none());
            if app.art_handles.len() >= 96 {
                app.art_handles.clear();
            }
        }
        app.art_handles.insert(id.to_owned(), server.load(path));
    }
    let handle = app.art_handles.get(id)?;
    images.contains(handle).then(|| handle.clone())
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
            theater::ButtonSpring::new(bg),
            BorderRadius::all(Val::Px(5.)),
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
    art: Res<theater::Art>,
    mut app: ResMut<GameAppState>,
) {
    if app.screen != AppScreen::Match {
        app.match_menu = None;
    }
    if app.nav.console != app.controller_mode() {
        app.nav.console = app.controller_mode();
        app.nav.follow = true;
        app.dirty = true;
    }
    navigation::sync(&mut app);
    if !app.dirty {
        return;
    }
    app.dirty = false;

    for e in &existing {
        commands.entity(e).despawn_recursive();
    }

    let bounds = app.ui_bounds();
    let screen = app.screen;
    let mut root = commands.spawn((
        UiRoot,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(bounds.min.x),
            top: Val::Px(bounds.min.y),
            width: Val::Px(bounds.width()),
            height: Val::Px(bounds.height()),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceBetween,
            row_gap: Val::Px(8.),
            overflow: if screen == AppScreen::Match {
                Overflow::clip()
            } else {
                Overflow {
                    x: OverflowAxis::Hidden,
                    y: OverflowAxis::Scroll,
                }
            },
            ..default()
        },
    ));
    // During a match only the battlefield scrolls. Commands stay in reach.
    if screen != AppScreen::Match {
        root.insert((navigation::ScrollArea(0), navigation::saved_scroll(&app, 0)));
    }
    root.with_children(|root| match screen {
        AppScreen::MainMenu if console::dashboard_enabled(&app) => {
            console::dashboard(root, &mut app, &art, &asset_server, &images)
        }
        AppScreen::MainMenu => theater::menu(root, &app, &art),
        AppScreen::Quests => rewards::build_quests_ui(root, &app),
        AppScreen::Campaign => build_campaign_ui(root, &app),
        AppScreen::CollectionDeckBuilder => {
            decks::build_collection_ui(root, &mut app, &asset_server, &images)
        }
        AppScreen::BoosterOpening => {
            celebration::build_booster_ui(root, &mut app, &asset_server, &images, &art)
        }
        AppScreen::LanLobby => build_lan_lobby_ui(root, &app),
        AppScreen::LanTrade => build_lan_trade_ui(root, &app),
        AppScreen::Credits => build_credits_ui(root, &app),
        AppScreen::VictorySummary => celebration::build_victory_ui(root, &app, &art),
        AppScreen::Match => board::build_match_ui(root, &mut app, &asset_server, &images, &art),
    });

    if let Some(menu) = app.match_menu {
        commands
            .spawn(overlay_bundle(0.75, bounds, app.viewport))
            .with_children(|panel| console::match_menu(panel, &app, &art, menu));
        return;
    }
    if let Some(card_id) = app.hovered_card.clone() {
        if app.screen == AppScreen::Match || app.nav.inspecting {
            // Show the full resolution face when explicitly inspecting a card.
            // Keep a compact hover preview during a match.
            let max_width = if app.nav.inspecting { 375.0 } else { 230.0 };
            let wide = bounds.height() < 540. && bounds.width() >= 510.;
            let art_width = if wide {
                ((bounds.height() - 28.) / 1.4).min(bounds.width() - 254.)
            } else {
                (bounds.width() - 28.).min((bounds.height() - 226.) / 1.4)
            }
            .clamp(90., max_width);
            commands
                .spawn((
                    zoom_preview_bundle(art_width, wide, bounds),
                    GlobalZIndex(if app.nav.inspecting { 101 } else { 60 }),
                ))
                .with_children(|z| {
                    build_zoom_preview(z, &mut app, &asset_server, &images, &card_id, art_width)
                });
        }
    }
    if app.screen == AppScreen::Match && app.picker.is_some() {
        commands
            .spawn(overlay_bundle(0.72, bounds, app.viewport))
            .with_children(|o| build_target_picker(o, &app));
    }
    if app.tutorial_open {
        commands
            .spawn((
                overlay_bundle(0.82, bounds, app.viewport),
                GlobalZIndex(100),
            ))
            .with_children(|o| build_tutorial_overlay(o, &app));
    }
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
                "{} | {} (Defeat all battles to unlock next chapter; Boss awards +200 XP & Bonus Booster)",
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
                    let key = format!("ch{}-b{}", def.index, b);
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
            if !app.lan.handshake_ok {
                spawn_btn(row, "Host LAN Session", UiAction::LanHostStart, Color::srgb(0.20, 0.46, 0.30), false);
                spawn_btn(
                    row,
                    &format!("Join Manual IP ({}:{})", app.lan_ui.manual_ip, MATCH_TCP_PORT),
                    UiAction::LanJoinManualIp,
                    Color::srgb(0.24, 0.36, 0.56),
                    false,
                );
            } else if app.lan.is_host && !app.lan.duel_invited {
                spawn_btn(row, "Invite to Duel", UiAction::LanStartDuel, Color::srgb(0.56, 0.24, 0.20), true);
                spawn_btn(row, "Open LAN Trade", UiAction::LanOpenTrade, Color::srgb(0.54, 0.38, 0.16), false);
            } else if !app.lan.is_host && app.lan.duel_invited {
                spawn_btn(row, "Accept Duel", UiAction::LanStartDuel, Color::srgb(0.56, 0.24, 0.20), true);
            }
            if app.lan.is_host || app.lan.is_connecting_or_connected() {
                spawn_btn(row, "Disconnect", UiAction::LanDisconnect, Color::srgb(0.38, 0.20, 0.22), false);
            }
        });

        if app.lan.handshake_ok {
            return;
        }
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
                            spawn_btn(row, key.label(), UiAction::Numpad(key), bg, false);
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
                Text::new("No LAN hosts detected yet. Select 'Host LAN Session' on one device or enter the host IP."),
                TextFont { font_size: 13.0, ..default() },
                TextColor(Color::srgb(0.68, 0.72, 0.80)),
            ));
        } else {
            for (idx, tracked) in peers.iter().enumerate() {
                let compat = tracked.peer.compatible;
                let label = if compat {
                    format!(
                        "JOIN {} ({}:{}) | {} [COMPATIBLE]",
                        tracked.peer.beacon.host_display_name,
                        tracked.host_ip,
                        tracked.peer.beacon.tcp_port,
                        tracked.peer.version_label
                    )
                } else {
                    format!(
                        "{} ({}) | {} [INCOMPATIBLE: {}]",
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
                "LAN TRADE  |  Your Offer: {} cards ({})  |  Peer Offer: {} cards ({})",
                app.trade_ui.my_offer_serials.len(),
                if app.trade_ui.my_locked {
                    "LOCKED"
                } else {
                    "Editing"
                },
                app.trade_ui.peer_offer_cards.len(),
                if app.trade_ui.peer_locked {
                    "LOCKED"
                } else {
                    "Editing"
                }
            )),
            TextFont {
                font_size: 18.0,
                ..default()
            },
            TextColor(Color::srgb(0.96, 0.86, 0.52)),
        ));

        col.spawn((
            Text::new(&app.trade_ui.status_message),
            TextFont {
                font_size: 14.0,
                ..default()
            },
            TextColor(Color::WHITE),
        ));

        app.render_trade_summary(col);
        if app.trade_ui.my_confirmed {
            spawn_btn(
                col,
                "Disconnect",
                UiAction::LanDisconnect,
                Color::srgb(0.50, 0.20, 0.22),
                false,
            );
            return;
        }

        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|row| {
            spawn_btn(
                row,
                "1. Lock Offer",
                UiAction::TradeLockOffer,
                Color::srgb(0.24, 0.38, 0.56),
                !app.trade_ui.my_locked,
            );
            spawn_btn(
                row,
                "2. Confirm Trade",
                UiAction::TradeConfirmCommit,
                if app.trade_ui.my_locked && app.trade_ui.peer_locked {
                    Color::srgb(0.20, 0.50, 0.28)
                } else {
                    Color::srgb(0.26, 0.26, 0.30)
                },
                app.trade_ui.my_locked && app.trade_ui.peer_locked,
            );
            spawn_btn(
                row,
                "Abort Trade",
                UiAction::TradeAbort,
                Color::srgb(0.50, 0.20, 0.22),
                false,
            );
        });

        col.spawn((
            Text::new("Select cards below to add them to your offer or remove them."),
            TextFont {
                font_size: 13.0,
                ..default()
            },
            TextColor(Color::srgb(0.82, 0.86, 0.94)),
        ));

        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|grid| {
            let max_page = app.profile.collection.owned.len().saturating_sub(1) / 18;
            let page = app.trade_page.min(max_page);
            for inst in app.profile.collection.owned.iter().skip(page * 18).take(18) {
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

    if app.trade_ui.my_confirmed {
        return;
    }
    let trade_pages = (app.profile.collection.owned.len().saturating_sub(1) / 18) + 1;
    if trade_pages > 1 {
        root.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|row| {
            spawn_btn(
                row,
                "< Previous Cards",
                UiAction::TradePage(-1),
                Color::srgb(0.24, 0.26, 0.32),
                false,
            );
            row.spawn((
                Text::new(format!(
                    "Page {} / {}",
                    app.trade_page.min(trade_pages - 1) + 1,
                    trade_pages
                )),
                TextColor(Color::WHITE),
            ));
            spawn_btn(
                row,
                "Next Cards >",
                UiAction::TradePage(1),
                Color::srgb(0.24, 0.26, 0.32),
                false,
            );
        });
    }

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
            Text::new("CREDITS | FANTASY CARD GAME"),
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
                    Text::new(format!("- {} | {}", dep.name, dep.role)),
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

fn overlay_bundle(alpha: f32, bounds: Rect, viewport: (f32, f32)) -> impl Bundle {
    (
        UiRoot,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            padding: UiRect {
                left: Val::Px(bounds.min.x),
                top: Val::Px(bounds.min.y),
                right: Val::Px(viewport.0 - bounds.max.x),
                bottom: Val::Px(viewport.1 - bounds.max.y),
            },
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.02, 0.02, 0.05, alpha)),
        ZIndex(80),
    )
}

fn zoom_preview_bundle(art_width: f32, wide: bool, bounds: Rect) -> impl Bundle {
    (
        UiRoot,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(bounds.max.x - art_width - if wide { 250. } else { 24. }),
            top: Val::Px(bounds.min.y + 4.),
            width: Val::Px(art_width + if wide { 246. } else { 20. }),
            padding: UiRect::all(Val::Px(8.0)),
            flex_direction: if wide {
                FlexDirection::Row
            } else {
                FlexDirection::Column
            },
            column_gap: Val::Px(10.),
            row_gap: Val::Px(4.0),
            border: UiRect::all(Val::Px(2.0)),
            ..default()
        },
        BackgroundColor(Color::srgb(0.03, 0.08, 0.12)),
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
    art_width: f32,
) {
    let art = try_load_card_art(app, asset_server, images, card_id);
    let Some(card) = app.db.get(card_id) else {
        return;
    };
    if let Some(h) = art {
        z.spawn((
            ImageNode::new(h),
            Node {
                width: Val::Px(art_width),
                height: Val::Px(art_width * 1.4),
                ..default()
            },
        ));
    }
    z.spawn(Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.,
        row_gap: Val::Px(4.),
        ..default()
    })
    .with_children(|z| {
        if app.nav.inspecting {
            spawn_btn(
                z,
                "Close",
                UiAction::CloseInspect,
                Color::srgb(0.26, 0.28, 0.34),
                false,
            );
        }
        let supply = app.profile.format_supply_badge(card);
        z.spawn((
            Text::new(format!(
                "#{} {} | {:?} (Cost {})",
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
    });
}

fn build_target_picker(o: &mut ChildBuilder, app: &GameAppState) {
    let Some(picker) = &app.picker else { return };
    o.spawn((
        Node {
            width: Val::Percent(90.0),
            max_width: Val::Px(880.0),
            max_height: Val::Percent(88.0),
            overflow: Overflow::scroll_y(),
            padding: UiRect::all(Val::Px(16.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            border: UiRect::all(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(Color::srgb(0.10, 0.11, 0.17)),
        BorderColor(Color::srgb(1.0, 0.85, 0.35)),
        navigation::ScrollArea(1),
        navigation::saved_scroll(app, 1),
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
        if !app.combat_report.is_empty() {
            panel.spawn((
                Text::new(format!("Last combat  •  {}", app.combat_report)),
                TextFont {
                    font_size: 15.,
                    ..default()
                },
                TextColor(Color::srgb(1., 0.84, 0.61)),
            ));
        }
        panel.spawn((
            Text::new("Choose a move or select Cancel to return to the board."),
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
            width: Val::Percent(90.0),
            max_width: Val::Px(560.0),
            max_height: Val::Percent(94.0),
            overflow: Overflow::scroll_y(),
            padding: UiRect::all(Val::Px(18.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(8.0),
            border: UiRect::all(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(Color::srgb(0.09, 0.10, 0.16)),
        BorderColor(Color::srgb(0.95, 0.82, 0.45)),
        navigation::ScrollArea(2),
        navigation::saved_scroll(app, 2),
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

fn is_targeted(app: &GameAppState, pid: u64) -> bool {
    pid != 0
        && app
            .picker
            .as_ref()
            .is_some_and(|pk| pk.options.iter().any(|o| o.permanent == Some(pid)))
}
