//! Screen navigation state for Main Menu, Campaign, Collection/Deck Builder, Boosters,
//! LAN Lobby & Atomic Trade, Match, Victory/Defeat/Draw + Stats, and Credits.

use fcg_ai::Difficulty;
use fcg_core::card::Faction;
use fcg_core::stats::MatchStats;
use fcg_progression::collection::CardInstance;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppScreen {
    MainMenu,
    Campaign,
    Quests,
    CollectionDeckBuilder,
    BoosterOpening,
    LanLobby,
    LanTrade,
    Match,
    VictorySummary,
    Credits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainMenuButton {
    Campaign,
    PlayEasy,
    PlayNormal,
    PlayHard,
    LanMultiplayer,
    Collection,
    Boosters,
    Credits,
    ToggleMute,
    Quit,
}

impl MainMenuButton {
    pub const ALL: [MainMenuButton; 10] = [
        MainMenuButton::Campaign,
        MainMenuButton::PlayEasy,
        MainMenuButton::PlayNormal,
        MainMenuButton::PlayHard,
        MainMenuButton::LanMultiplayer,
        MainMenuButton::Collection,
        MainMenuButton::Boosters,
        MainMenuButton::Credits,
        MainMenuButton::ToggleMute,
        MainMenuButton::Quit,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchMode {
    QuickAi(Difficulty),
    CampaignBattle {
        chapter: u8,
        battle: u8,
        is_boss: bool,
        difficulty: Difficulty,
    },
    LanHost,
    LanGuest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VictoryButton {
    Rematch,
    ContinueCampaign,
    BackToMenu,
}

impl VictoryButton {
    pub const ALL: [VictoryButton; 3] = [
        VictoryButton::Rematch,
        VictoryButton::ContinueCampaign,
        VictoryButton::BackToMenu,
    ];
}

#[derive(Debug, Clone)]
pub struct VictoryScreenState {
    pub stats: MatchStats,
    pub difficulty: Difficulty,
    pub mode: MatchMode,
    pub focused_button: usize,
    pub celebration_elapsed_secs: f32,
}

impl VictoryScreenState {
    pub fn new(stats: MatchStats, difficulty: Difficulty, mode: MatchMode) -> Self {
        Self {
            stats,
            difficulty,
            mode,
            focused_button: 0,
            celebration_elapsed_secs: 0.0,
        }
    }

    pub fn selected_button(&self) -> VictoryButton {
        VictoryButton::ALL[self.focused_button % VictoryButton::ALL.len()]
    }

    pub fn move_focus(&mut self, delta: isize) {
        let len = VictoryButton::ALL.len() as isize;
        self.focused_button = ((self.focused_button as isize + delta).rem_euclid(len)) as usize;
    }
}

#[derive(Debug, Clone, Default)]
pub struct CampaignScreenState {
    pub selected_chapter: u8,
    pub selected_battle: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckPanel {
    Collection,
    New,
    Swap,
    Search,
    Saved,
    Build,
    Rename(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckPrompt {
    Starter(usize),
    Load(usize),
    Delete(usize),
    Fill,
}

#[derive(Debug, Clone)]
pub struct CollectionScreenState {
    pub filter_faction: Option<Faction>,
    pub owned_only: bool,
    pub deck_only: bool,
    pub panel: DeckPanel,
    pub confirmation: Option<DeckPrompt>,
    pub locked_ids: std::collections::HashSet<String>,
    pub auto_factions: Vec<Faction>,
    pub targets: [usize; 4],
    pub deck_name: String,
    pub filters: [usize; 5],
    pub show_filters: bool,
    pub query: String,
    pub swap_in: String,
    pub page: usize,
    pub selected_card_id: String,
    pub status_message: String,
}

impl Default for CollectionScreenState {
    fn default() -> Self {
        Self {
            filter_faction: None,
            owned_only: true,
            deck_only: false,
            panel: DeckPanel::Collection,
            confirmation: None,
            locked_ids: Default::default(),
            auto_factions: Vec::new(),
            targets: crate::profile::DEFAULT_DECK_TARGETS,
            deck_name: String::new(),
            filters: [0; 5],
            show_filters: false,
            query: String::new(),
            swap_in: String::new(),
            page: 0,
            selected_card_id: "0001".to_string(),
            status_message: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BoosterScreenState {
    pub last_opened_cards: Vec<CardInstance>,
    pub status_message: String,
}

#[derive(Debug, Clone)]
pub struct LanLobbyUiState {
    pub is_hosting: bool,
    pub manual_ip: String,
    pub selected_peer_index: usize,
    pub status_banner: String,
    pub connected_peer_name: Option<String>,
}

impl Default for LanLobbyUiState {
    fn default() -> Self {
        Self {
            is_hosting: false,
            manual_ip: "127.0.0.1".to_string(),
            selected_peer_index: 0,
            status_banner: "Scanning local Wi-Fi for players on the same version...".into(),
            connected_peer_name: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LanTradeUiState {
    pub trade_id: String,
    pub my_offer_serials: Vec<String>,
    pub peer_offer_cards: Vec<CardInstance>,
    pub my_locked: bool,
    pub peer_locked: bool,
    pub my_confirmed: bool,
    pub peer_confirmed: bool,
    pub status_message: String,
}
