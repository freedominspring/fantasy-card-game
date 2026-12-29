//! 5-Chapter single-player campaign, XP rewards, and player levels 1–30+.
//!
//! Spec rules:
//! - Levels 1..=30 require `200 + 50 * (L - 1)` XP per level.
//! - Past level 30, every 2,000 XP awards cosmetic shards.
//! - Levels unlock cards and cosmetics only — never bonus stats in multiplayer.

use fcg_core::card::Faction;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum XpActivity {
    FirstCampaignWin,
    ReplayCampaignWin,
    LocalMultiplayerWin,
    AiPracticeWin,
    CompletedMatchLoss,
    OptionalObjectiveFirstTime,
    ChapterBossFirstDefeat,
}

impl XpActivity {
    pub fn xp_amount(self) -> u32 {
        match self {
            XpActivity::FirstCampaignWin => 150,
            XpActivity::ReplayCampaignWin => 60,
            XpActivity::LocalMultiplayerWin => 120,
            XpActivity::AiPracticeWin => 60,
            XpActivity::CompletedMatchLoss => 30,
            XpActivity::OptionalObjectiveFirstTime => 40,
            XpActivity::ChapterBossFirstDefeat => 200,
        }
    }
}

/// Definition of a campaign chapter from the design spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChapterDef {
    pub index: u8,
    pub title: &'static str,
    pub theme_faction: Option<Faction>,
    pub regular_battles: u8,
    pub has_boss: bool,
}

pub const CAMPAIGN_CHAPTERS: [ChapterDef; 6] = [
    ChapterDef {
        index: 0,
        title: "Prologue: The Village Road",
        theme_faction: None,
        regular_battles: 4,
        has_boss: false,
    },
    ChapterDef {
        index: 1,
        title: "1. The Greenwood",
        theme_faction: Some(Faction::Verdant),
        regular_battles: 6,
        has_boss: true,
    },
    ChapterDef {
        index: 2,
        title: "2. The Frozen Pass",
        theme_faction: Some(Faction::Frost),
        regular_battles: 6,
        has_boss: true,
    },
    ChapterDef {
        index: 3,
        title: "3. The Sunken Desert",
        theme_faction: Some(Faction::Ember),
        regular_battles: 6,
        has_boss: true,
    },
    ChapterDef {
        index: 4,
        title: "4. The Starlit Kingdom",
        theme_faction: Some(Faction::Dawn),
        regular_battles: 6,
        has_boss: true,
    },
    ChapterDef {
        index: 5,
        title: "5. The Shadow Crown",
        theme_faction: Some(Faction::Shadow),
        regular_battles: 6,
        has_boss: true,
    },
];

/// XP required to advance from `level` to `level + 1` for levels 1..=30.
pub fn xp_for_level(level: u32) -> u32 {
    if level <= 30 {
        200 + 50 * (level.saturating_sub(1))
    } else {
        2_000
    }
}

/// Player progression state (XP, level, cosmetic shards, and campaign unlocks).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerProgress {
    pub level: u32,
    pub xp_in_level: u32,
    pub total_xp: u64,
    pub cosmetic_shards: u32,
    pub bonus_boosters_earned: u32,
    pub bonus_renowned_earned: u32,
    pub completed_battles: HashSet<String>,
    pub defeated_bosses: HashSet<u8>,
}

impl Default for PlayerProgress {
    fn default() -> Self {
        Self {
            level: 1,
            xp_in_level: 0,
            total_xp: 0,
            cosmetic_shards: 0,
            bonus_boosters_earned: 0,
            bonus_renowned_earned: 0,
            completed_battles: HashSet::new(),
            defeated_bosses: HashSet::new(),
        }
    }
}

impl PlayerProgress {
    /// Award XP and process level-ups (or post-level-30 cosmetic shard milestones).
    pub fn add_xp(&mut self, amount: u32) -> u32 {
        self.total_xp += amount as u64;
        self.xp_in_level += amount;
        let mut levels_gained = 0;

        while self.xp_in_level >= xp_for_level(self.level) {
            let needed = xp_for_level(self.level);
            self.xp_in_level -= needed;
            if self.level < 30 {
                self.level += 1;
                levels_gained += 1;
                // Levels 2..=28 grant 27 total level-up boosters across levels 1..=30
                if self.level <= 28 {
                    self.bonus_boosters_earned += 1;
                }
            } else {
                // Past level 30, every 2,000 XP awards cosmetic shards
                self.cosmetic_shards += 100;
            }
        }
        levels_gained
    }

    /// Check whether a chapter is unlocked (Prologue is always unlocked; Chapter N requires N-1).
    pub fn is_chapter_unlocked(&self, chapter: u8) -> bool {
        if chapter == 0 {
            return true;
        }
        let prev = chapter - 1;
        let prev_def = &CAMPAIGN_CHAPTERS[prev as usize];
        let all_regular = (0..prev_def.regular_battles).all(|b| {
            self.completed_battles
                .contains(&format!("ch{}-b{}", prev, b))
        });
        if prev_def.has_boss {
            all_regular && self.defeated_bosses.contains(&prev)
        } else {
            all_regular
        }
    }

    /// Record a campaign battle win and grant appropriate XP/boss rewards.
    pub fn record_campaign_win(&mut self, chapter: u8, battle_index: u8, is_boss: bool) -> u32 {
        if is_boss {
            let first = self.defeated_bosses.insert(chapter);
            if first {
                self.bonus_boosters_earned += 1;
                self.bonus_renowned_earned += 1;
                self.add_xp(
                    XpActivity::FirstCampaignWin.xp_amount()
                        + XpActivity::ChapterBossFirstDefeat.xp_amount(),
                )
            } else {
                self.add_xp(XpActivity::ReplayCampaignWin.xp_amount())
            }
        } else {
            let key = format!("ch{}-b{}", chapter, battle_index);
            let first = self.completed_battles.insert(key);
            let xp = if first {
                XpActivity::FirstCampaignWin.xp_amount()
            } else {
                XpActivity::ReplayCampaignWin.xp_amount()
            };
            self.add_xp(xp)
        }
    }
}
