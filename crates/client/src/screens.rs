//! Screen navigation state for Main Menu, Singleplayer Match, Victory/Defeat/Draw + Stats, and Credits.

use fcg_ai::Difficulty;
use fcg_core::stats::MatchStats;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppScreen {
    MainMenu,
    Match,
    VictorySummary,
    Credits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainMenuButton {
    PlayEasy,
    PlayNormal,
    PlayHard,
    Credits,
    ToggleMute,
    Quit,
}

impl MainMenuButton {
    pub const ALL: [MainMenuButton; 6] = [
        MainMenuButton::PlayEasy,
        MainMenuButton::PlayNormal,
        MainMenuButton::PlayHard,
        MainMenuButton::Credits,
        MainMenuButton::ToggleMute,
        MainMenuButton::Quit,
    ];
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
    pub focused_button: usize,
    pub celebration_elapsed_secs: f32,
}

impl VictoryScreenState {
    pub fn new(stats: MatchStats, difficulty: Difficulty) -> Self {
        Self {
            stats,
            difficulty,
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
