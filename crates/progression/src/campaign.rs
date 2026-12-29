//! 5-Chapter single-player campaign, XP rewards, and player levels 1–30+.
//!
//! Spec rules:
//! - Levels 1..=30 require `200 + 50 * (L - 1)` XP per level.
//! - Past level 30, every 2,000 XP awards cosmetic shards.
//! - Levels unlock cards and cosmetics only — never bonus stats in multiplayer.

use fcg_core::card::{Faction, Rarity};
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

/// XP to the next level, or to the next shard award at the level cap.
pub fn xp_for_level(level: u32) -> u32 {
    if level < 30 {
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
        if chapter as usize >= CAMPAIGN_CHAPTERS.len() {
            return false;
        }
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

    /// Unique award IDs let older saves collect missing first-win and level cards once.
    /// 34 regular battles + 5 bosses + 12 level cards + 3 × 23 starter cards = 120.
    pub fn earned_direct_cards(&self, choice_budget: usize) -> Vec<(String, Rarity)> {
        let mut awards = Vec::new();
        // After the four Folk prologue wins, all three starter lists are known.
        // Spread the remaining Choice cards over 27 regular battles. The last
        // regular battles of chapters 3, 4 and 5 award Renowned instead.
        let mut choice_progress = 0;
        for chapter in CAMPAIGN_CHAPTERS {
            for battle in 0..chapter.regular_battles {
                let id = format!("ch{}-b{}", chapter.index, battle);
                let rarity = match (chapter.index, battle) {
                    (0, _) => Rarity::Folk,
                    (3..=5, 5) => Rarity::Renowned,
                    _ => {
                        choice_progress += choice_budget.min(27);
                        if choice_progress >= 27 {
                            choice_progress -= 27;
                            Rarity::Choice
                        } else {
                            Rarity::Folk
                        }
                    }
                };
                if self.completed_battles.contains(&id) {
                    awards.push((id, rarity));
                }
            }
            if chapter.has_boss && self.defeated_bosses.contains(&chapter.index) {
                awards.push((format!("boss-{}", chapter.index), Rarity::Renowned));
            }
        }
        for level in 2..=self.level.min(30) {
            let rarity = match level {
                3 | 6 | 9 | 12 => Rarity::Choice,
                5 | 10 | 15 | 18 | 21 | 24 => Rarity::Renowned,
                20 | 30 => Rarity::Crown,
                _ => continue,
            };
            awards.push((format!("level-{level}"), rarity));
        }
        awards
    }

    /// Record a campaign win and return XP earned for the post-match summary.
    pub fn record_campaign_win(&mut self, chapter: u8, battle_index: u8, is_boss: bool) -> u32 {
        let Some(def) = CAMPAIGN_CHAPTERS.get(chapter as usize) else {
            return 0;
        };
        if !self.is_chapter_unlocked(chapter)
            || (is_boss && !def.has_boss)
            || (!is_boss && battle_index >= def.regular_battles)
        {
            return 0;
        }
        let first = if is_boss {
            self.defeated_bosses.insert(chapter)
        } else {
            self.completed_battles
                .insert(format!("ch{chapter}-b{battle_index}"))
        };
        let xp = match (first, is_boss) {
            (true, true) => {
                self.bonus_boosters_earned += 1;
                self.bonus_renowned_earned += 1;
                XpActivity::FirstCampaignWin.xp_amount()
                    + XpActivity::ChapterBossFirstDefeat.xp_amount()
            }
            (true, false) => XpActivity::FirstCampaignWin.xp_amount(),
            (false, _) => XpActivity::ReplayCampaignWin.xp_amount(),
        };
        self.add_xp(xp);
        xp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_reports_xp_and_rewards_each_boss_once() {
        let mut progress = PlayerProgress::default();
        assert_eq!(progress.record_campaign_win(1, 0, true), 0);
        assert_eq!(progress.record_campaign_win(0, 4, false), 0);
        assert_eq!(progress.record_campaign_win(0, 0, true), 0);
        assert!(!progress.is_chapter_unlocked(6));
        for battle in 0..4 {
            assert_eq!(progress.record_campaign_win(0, battle, false), 150);
        }
        assert_eq!(progress.record_campaign_win(0, 0, false), 60);
        assert_eq!(progress.record_campaign_win(1, 0, true), 350);
        assert_eq!(progress.record_campaign_win(1, 0, true), 60);
        assert_eq!(progress.total_xp, 1070);
        assert_eq!(progress.bonus_renowned_earned, 1);
        assert_eq!(progress.bonus_boosters_earned, progress.level);
    }

    #[test]
    fn max_level_keeps_remainder_and_grants_shards_every_two_thousand_xp() {
        let mut progress = PlayerProgress::default();
        let to_cap: u32 = (1..30).map(xp_for_level).sum();
        assert_eq!(progress.add_xp(to_cap + 1999), 29);
        assert_eq!(progress.level, 30);
        assert_eq!(progress.cosmetic_shards, 0);
        assert_eq!(progress.add_xp(2002), 0);
        assert_eq!(progress.cosmetic_shards, 200);
        assert_eq!(progress.xp_in_level, 1);
        assert_eq!(progress.bonus_boosters_earned, 27);
    }
}
