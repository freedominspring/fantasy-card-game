//! Apply match, quest and level rewards on the local device.
use super::*;

impl GameAppState {
    pub(super) fn persist(&mut self) {
        self.save_error = self
            .profile
            .save_default()
            .err()
            .map(|e| format!("Save failed. {e}"));
    }

    pub(super) fn save_audio(&mut self) {
        self.profile.audio_settings = self.audio_settings;
        self.persist();
    }

    pub(super) fn award_match_rewards(
        &mut self,
        won: bool,
        round: u32,
        conceded_early: bool,
    ) -> ProgressionSnapshot {
        let level_before = self.profile.progress.level;
        let packs = self.profile.total_pending_boosters();
        let progress = &mut self.profile.progress;
        let xp_earned = match self.match_mode {
            _ if conceded_early => 0,
            MatchMode::CampaignBattle {
                chapter,
                battle,
                is_boss,
                ..
            } if won => progress.record_campaign_win(chapter, battle, is_boss),
            mode => {
                let xp = if !won {
                    XpActivity::CompletedMatchLoss
                } else if matches!(mode, MatchMode::LanHost | MatchMode::LanGuest) {
                    XpActivity::LocalMultiplayerWin
                } else {
                    XpActivity::AiPracticeWin
                }
                .xp_amount();
                progress.add_xp(xp);
                xp
            }
        };
        self.profile.play_timer.finish_match(round, conceded_early);
        let rewards = self.profile.claim_progression_rewards(&self.db);
        let gained = self.profile.total_pending_boosters().saturating_sub(packs);
        self.reward_summary = if conceded_early {
            "Early concession. No XP, quest progress or booster time earned.".into()
        } else {
            format!(
                "Cards earned: {}   |   Boosters earned: {gained}",
                rewards.len()
            )
        };
        self.reward_sounds(level_before, packs);
        ProgressionSnapshot {
            xp_earned,
            level_before,
            level_after: self.profile.progress.level,
            xp_in_level: self.profile.progress.xp_in_level,
            xp_for_next_level: xp_for_level(self.profile.progress.level),
            booster_timer_secs: self.profile.booster_timer_secs(),
            booster_target_secs: BOOSTER_INTERVAL_SECS,
        }
    }

    fn reward_sounds(&mut self, previous_level: u32, previous_packs: u32) {
        if self.profile.total_pending_boosters() > previous_packs {
            self.pending_sfx.push("booster_earned".into());
        }
        if self.profile.progress.level > previous_level {
            self.pending_sfx.push("level_up".into());
        }
    }

    pub(super) fn record_quest_progress(&mut self, stats: &MatchStats, conceded_early: bool) {
        if self.profile.tutorial_seen && !conceded_early {
            let q = &mut self.profile.quests;
            q.refresh();
            let old = q.pending_xp;
            q.record(stats);
            if q.pending_xp > old {
                self.reward_summary
                    .push_str(&format!("   |   Claim {} XP in Quests", q.pending_xp));
            }
        }
        self.persist();
    }

    pub(super) fn claim_quests(&mut self) {
        let (xp, shards) = self.profile.quests.claim();
        if xp == 0 && shards == 0 {
            return;
        }
        let level = self.profile.progress.level;
        let packs = self.profile.total_pending_boosters();
        self.profile.progress.add_xp(xp);
        self.profile.progress.cosmetic_shards += shards;
        self.profile.claim_progression_rewards(&self.db);
        self.reward_sounds(level, packs);
        self.status_banner = format!("Claimed {xp} XP and {shards} cosmetic shards.");
        self.persist();
        self.dirty = true;
    }
}

pub(super) fn build_quests_ui(root: &mut ChildBuilder, app: &GameAppState) {
    let q = &app.profile.quests;
    let gold = Color::srgb(0.96, 0.86, 0.52);
    let blue = Color::srgb(0.22, 0.35, 0.52);
    root.spawn((
        Text::new("Daily quests"),
        TextFont {
            font_size: 30.,
            ..default()
        },
        TextColor(gold),
    ));
    root.spawn(Text::new("Complete matches to earn 50 XP and 10 weekly points per quest. Three new quests each day, up to six unfinished. Replace one per day."));
    for (index, (goal, count)) in q.active.iter().enumerate() {
        let (label, target) = goal.objective();
        root.spawn(Node {
            align_items: AlignItems::Center,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(16.),
            ..default()
        })
        .with_children(|row| {
            row.spawn(Text::new(format!("{label}   {count} / {target}")));
            if !q.replaced {
                spawn_btn(row, "Replace", UiAction::ReplaceQuest(index), blue, false);
            }
        });
    }
    if q.active.is_empty() {
        root.spawn(Text::new(
            "All quests complete. New quests arrive at midnight.",
        ));
    }
    root.spawn((
        Text::new(format!(
            "Weekly track   {} / 100   |   Resets Monday",
            q.points
        )),
        TextColor(gold),
    ));
    root.spawn(Text::new("Earn 100 XP at 20, 40, 60 and 80 points. Earn 200 XP and 100 cosmetic shards at 100 points. Unclaimed rewards carry over."));
    if q.pending_xp > 0 {
        spawn_btn(
            root,
            &format!("Claim {} XP and {} shards", q.pending_xp, q.pending_shards),
            UiAction::ClaimQuests,
            Color::srgb(0.18, 0.46, 0.28),
            false,
        );
    }
    root.spawn(Text::new(
        app.save_error.as_deref().unwrap_or(&app.status_banner),
    ));
    spawn_btn(root, "Back to Main Menu", UiAction::BackToMenu, blue, false);
}
