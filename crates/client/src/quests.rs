//! Offline daily challenges. Completed rewards are banked across week boundaries
//! until claimed, independently from the six slots for unfinished objectives.
use chrono::{Datelike, Local, NaiveDate};
use fcg_core::card::CardType;
use fcg_core::stats::{MatchOutcome, MatchStats};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Goal {
    Lands,
    Victory,
    Block,
    Crystal,
    Spells,
    Soldiers,
    Damage,
    Matches,
}

impl Goal {
    const ALL: [Self; 8] = [
        Self::Lands,
        Self::Victory,
        Self::Block,
        Self::Crystal,
        Self::Spells,
        Self::Soldiers,
        Self::Damage,
        Self::Matches,
    ];

    pub fn objective(self) -> (&'static str, u32) {
        match self {
            Self::Lands => ("Play Lands", 10),
            Self::Victory => ("Win a match", 1),
            Self::Block => ("Block with Soldiers", 5),
            Self::Crystal => ("Store Crystal", 3),
            Self::Spells => ("Cast Spells", 4),
            Self::Soldiers => ("Play Soldiers", 8),
            Self::Damage => ("Deal damage", 30),
            Self::Matches => ("Complete matches", 2),
        }
    }

    fn earned(self, s: &MatchStats) -> u32 {
        let played = |ty| s.cards_played_by_type.get(&ty).copied().unwrap_or(0);
        match self {
            Self::Lands => played(CardType::Land),
            Self::Victory => u32::from(s.outcome == MatchOutcome::Victory),
            Self::Block => s.soldiers_blocked,
            Self::Crystal => s.crystals_stored,
            Self::Spells => s.spells_cast,
            Self::Soldiers => played(CardType::Soldier),
            Self::Damage => s.damage_dealt,
            Self::Matches => 1,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QuestLog {
    last_day: Option<i32>,
    pub active: Vec<(Goal, u32)>,
    pub replaced: bool,
    pub points: u32,
    pub pending_xp: u32,
    pub pending_shards: u32,
}

impl QuestLog {
    pub fn refresh(&mut self) -> bool {
        self.refresh_on(Local::now().date_naive())
    }

    fn next_goal(&self, seed: usize) -> Option<Goal> {
        // Older or damaged saves may already contain every goal. Stop after
        // one full rotation so a replacement cannot hang the game.
        Goal::ALL
            .iter()
            .cycle()
            .skip(seed % Goal::ALL.len())
            .take(Goal::ALL.len())
            .copied()
            .find(|g| !self.active.iter().any(|(current, _)| current == g))
    }

    fn refresh_on(&mut self, date: NaiveDate) -> bool {
        let day = date.num_days_from_ce();
        if self.last_day.is_some_and(|d| day <= d) {
            return false;
        }
        let monday = day - date.weekday().num_days_from_monday() as i32;
        if self.last_day.is_none_or(|d| d < monday) {
            self.points = 0;
        }
        self.last_day = Some(day);
        self.replaced = false;
        for _ in 0..3 {
            if self.active.len() >= 6 {
                break;
            }
            let Some(next) = self.next_goal((day as usize).wrapping_mul(3)) else {
                break;
            };
            self.active.push((next, 0));
        }
        true
    }

    pub fn replace(&mut self, index: usize) -> bool {
        if self.replaced || index >= self.active.len() {
            return false;
        }
        let Some(next) = self.next_goal(self.last_day.unwrap_or_default() as usize) else {
            return false;
        };
        self.active[index] = (next, 0);
        self.replaced = true;
        true
    }

    pub fn record(&mut self, stats: &MatchStats) {
        for (goal, count) in &mut self.active {
            *count += goal.earned(stats);
        }
        self.bank_finished();
    }

    fn bank_finished(&mut self) {
        let before = self.active.len();
        self.active
            .retain(|(goal, count)| *count < goal.objective().1);
        for _ in self.active.len()..before {
            self.pending_xp += 50;
            if self.points < 100 {
                self.points += 10;
                if self.points == 100 {
                    self.pending_xp += 200;
                    self.pending_shards += 100;
                } else if self.points.is_multiple_of(20) {
                    self.pending_xp += 100;
                }
            }
        }
    }

    pub fn claim(&mut self) -> (u32, u32) {
        (
            std::mem::take(&mut self.pending_xp),
            std::mem::take(&mut self.pending_shards),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_when_every_goal_is_present_preserves_progress_and_daily_swap() {
        let mut log = QuestLog {
            active: Goal::ALL.into_iter().map(|g| (g, 1)).collect(),
            ..Default::default()
        };
        let before = log.active.clone();
        assert!(!log.replace(0));
        assert_eq!(log.active, before);
        assert!(!log.replaced);

        let (available, _) = log.active.pop().unwrap();
        assert!(log.replace(0));
        assert_eq!(log.active[0], (available, 0));
        assert!(log.replaced);
    }

    #[test]
    fn daily_limit_and_rollback_survive_reload() {
        let mut log = QuestLog::default();
        let day = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        assert!(log.refresh_on(day));
        assert_eq!(log.active.len(), 3);
        let old = log.active[0];
        assert!(log.replace(0));
        assert_ne!(log.active[0], old);
        let mut log: QuestLog =
            serde_json::from_str(&serde_json::to_string(&log).unwrap()).unwrap();
        assert!(!log.refresh_on(day.pred_opt().unwrap()));
        assert!(!log.refresh_on(day));
        assert!(!log.replace(1));
        assert!(log.refresh_on(day.succ_opt().unwrap()));
        assert!(log.replace(2));
        assert!(log.refresh_on(day + chrono::Duration::days(2)));
        assert_eq!(log.active.len(), 6);
    }

    #[test]
    fn track_banks_once_and_pending_rewards_roll_over() {
        let mut log = QuestLog::default();
        let monday = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        for day in 0..4 {
            log.refresh_on(monday + chrono::Duration::days(day));
            for (_, count) in &mut log.active {
                *count = 100;
            }
            log.bank_finished();
            log.bank_finished();
        }
        assert_eq!(log.points, 100);
        log.refresh_on(monday + chrono::Duration::days(7));
        assert_eq!(log.points, 0);
        assert_eq!(log.claim(), (12 * 50 + 4 * 100 + 200, 100));
        assert_eq!(log.claim(), (0, 0));
    }
}
