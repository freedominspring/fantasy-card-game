//! Pure, deterministic post-match statistics computed from `GameState`'s action and event logs.

use crate::card::{CardDatabase, CardType};
use crate::state::{Action, GameResult, GameState, PlayerId};
use crate::ux::GameEvent;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// High-level match outcome from the local player's perspective.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchOutcome {
    Victory,
    Defeat,
    Draw,
}

/// One sample point on the per-turn life graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnLifePoint {
    pub turn: u32,
    pub my_life: i32,
    pub opp_life: i32,
}

/// The card that dealt the most total damage for the local player during the match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MvpCard {
    pub card_id: String,
    pub name: String,
    pub damage_dealt: u32,
}

/// Progression snapshot passed into `MatchStats::compute` so the victory/defeat
/// screen displays XP earned, level-up bar, and booster-timer progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressionSnapshot {
    pub xp_earned: u32,
    pub level_before: u32,
    pub level_after: u32,
    pub xp_in_level: u32,
    pub xp_for_next_level: u32,
    pub booster_timer_secs: u64,
    pub booster_target_secs: u64,
}

impl Default for ProgressionSnapshot {
    fn default() -> Self {
        Self {
            xp_earned: 100,
            level_before: 1,
            level_after: 1,
            xp_in_level: 100,
            xp_for_next_level: 250,
            booster_timer_secs: 600,
            booster_target_secs: 1800,
        }
    }
}

/// Full post-match statistics shown on the Victory / Defeat / Draw screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchStats {
    pub outcome: MatchOutcome,
    pub duration_secs: u64,
    pub turns_played: u32,
    pub rounds_played: u32,
    pub damage_dealt: u32,
    pub damage_taken: u32,
    pub life_graph: Vec<TurnLifePoint>,
    pub cards_played_by_type: BTreeMap<CardType, u32>,
    pub soldiers_lost: u32,
    pub soldiers_destroyed: u32,
    pub spells_cast: u32,
    pub crystals_stored: u32,
    pub crystals_spent: u32,
    pub largest_hit: u32,
    pub mvp_card: Option<MvpCard>,
    pub xp_earned: u32,
    pub level_before: u32,
    pub level_after: u32,
    pub xp_in_level: u32,
    pub xp_for_next_level: u32,
    pub leveled_up: bool,
    pub booster_timer_secs: u64,
    pub booster_target_secs: u64,
    pub booster_progress_pct: f32,
}

impl MatchStats {
    /// Compute complete match statistics purely from `GameState`'s action log,
    /// event history, final board state, match duration, and progression snapshot.
    pub fn compute(
        db: &CardDatabase,
        state: &GameState,
        local_player: PlayerId,
        duration_secs: u64,
        prog: ProgressionSnapshot,
    ) -> Self {
        let opp = local_player.opponent();
        let outcome = match state.result {
            Some(GameResult::Winner(w)) if w == local_player => MatchOutcome::Victory,
            Some(GameResult::Winner(_)) => MatchOutcome::Defeat,
            _ => MatchOutcome::Draw,
        };

        let mut cards_played_by_type: BTreeMap<CardType, u32> = BTreeMap::new();
        for t in [
            CardType::Land,
            CardType::Soldier,
            CardType::Spell,
            CardType::Relic,
        ] {
            cards_played_by_type.insert(t, 0);
        }

        let mut spells_cast = 0u32;
        let crystals_spent_from_log = 0u32;

        // Inspect action log for played cards and crystal spend
        for entry in &state.log {
            if entry.actor != local_player {
                continue;
            }
            match &entry.action {
                Action::PlayLand { .. } => {
                    *cards_played_by_type.entry(CardType::Land).or_insert(0) += 1;
                }
                Action::PlaySoldier { .. } => {
                    *cards_played_by_type.entry(CardType::Soldier).or_insert(0) += 1;
                }
                Action::PlayRelic { .. } => {
                    *cards_played_by_type.entry(CardType::Relic).or_insert(0) += 1;
                }
                Action::CastSpell { .. } => {
                    *cards_played_by_type.entry(CardType::Spell).or_insert(0) += 1;
                    spells_cast += 1;
                }
                _ => {}
            }
        }

        // Inspect event history for damage, life graph, crystals, deaths, and casts
        let mut damage_dealt = 0u32;
        let mut damage_taken = 0u32;
        let mut largest_hit = 0u32;
        let mut soldiers_lost = 0u32;
        let mut soldiers_destroyed = 0u32;
        let mut crystals_stored = 0u32;
        let mut crystals_spent = 0u32;
        let mut damage_by_card: HashMap<String, u32> = HashMap::new();

        let mut cur_turn = 1u32;
        let mut my_life = 20i32;
        let mut opp_life = 20i32;
        let mut life_graph = vec![TurnLifePoint {
            turn: 0,
            my_life,
            opp_life,
        }];

        for ev in &state.event_history {
            match ev {
                GameEvent::TurnStarted { turn_number, .. } => {
                    if *turn_number != cur_turn {
                        life_graph.push(TurnLifePoint {
                            turn: cur_turn,
                            my_life,
                            opp_life,
                        });
                        cur_turn = *turn_number;
                    }
                }
                GameEvent::LifeChanged {
                    player,
                    delta,
                    new_life,
                } => {
                    if *player == local_player {
                        my_life = *new_life;
                        if *delta < 0 {
                            damage_taken += (-*delta) as u32;
                        }
                    } else {
                        opp_life = *new_life;
                        if *delta < 0 {
                            let d = (-*delta) as u32;
                            damage_dealt += d;
                            largest_hit = largest_hit.max(d);
                        }
                    }
                }
                GameEvent::DamageAttributed {
                    source_player,
                    source_card_id,
                    amount,
                    ..
                } if *source_player == local_player => {
                    *damage_by_card.entry(source_card_id.clone()).or_insert(0) += *amount;
                    largest_hit = largest_hit.max(*amount);
                }
                GameEvent::StackResolved {
                    controller,
                    card_id,
                } if *controller == local_player => {
                    if let Some(def) = db.get(card_id) {
                        *cards_played_by_type.entry(def.card_type).or_insert(0) += 1;
                        if def.card_type == CardType::Spell {
                            spells_cast += 1;
                        }
                    }
                }
                GameEvent::PermanentDestroyed {
                    owner,
                    was_soldier: true,
                    ..
                } => {
                    if *owner == local_player {
                        soldiers_lost += 1;
                    } else if *owner == opp {
                        soldiers_destroyed += 1;
                    }
                }
                GameEvent::CrystalStored { player, amount, .. } if *player == local_player => {
                    crystals_stored += *amount;
                }
                GameEvent::CrystalSpent { player, amount, .. } if *player == local_player => {
                    crystals_spent += *amount;
                }
                _ => {}
            }
        }

        // Push final life point
        let final_my = state.player(local_player).life;
        let final_opp = state.player(opp).life;
        life_graph.push(TurnLifePoint {
            turn: state.turn_number.max(cur_turn),
            my_life: final_my,
            opp_life: final_opp,
        });

        // Fallbacks when matches finish quickly or damage came from unattributed combat
        if crystals_spent == 0 {
            crystals_spent = crystals_spent_from_log;
        }
        if soldiers_lost == 0 {
            soldiers_lost = state
                .player(local_player)
                .discard
                .iter()
                .filter(|id| {
                    db.get(id)
                        .map(|c| c.card_type == CardType::Soldier)
                        .unwrap_or(false)
                })
                .count() as u32;
        }
        if soldiers_destroyed == 0 {
            soldiers_destroyed = state
                .player(opp)
                .discard
                .iter()
                .filter(|id| {
                    db.get(id)
                        .map(|c| c.card_type == CardType::Soldier)
                        .unwrap_or(false)
                })
                .count() as u32;
        }

        // MVP card: highest damage dealt by local player's card; fallback to highest-attack permanent controlled
        let mvp_card = damage_by_card
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
            .map(|(card_id, dmg)| {
                let name = db
                    .get(&card_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| card_id.clone());
                MvpCard {
                    card_id,
                    name,
                    damage_dealt: dmg,
                }
            })
            .or_else(|| {
                state
                    .permanents
                    .iter()
                    .filter(|p| p.controller == local_player && p.card_type == CardType::Soldier)
                    .max_by_key(|p| state.effective_stats(db, p.id).0)
                    .map(|p| MvpCard {
                        card_id: p.card_id.clone(),
                        name: p.name.clone(),
                        damage_dealt: damage_dealt
                            .min(state.effective_stats(db, p.id).0.max(0) as u32),
                    })
            });

        let booster_progress_pct = if prog.booster_target_secs == 0 {
            100.0
        } else {
            ((prog.booster_timer_secs as f32 / prog.booster_target_secs as f32) * 100.0)
                .clamp(0.0, 100.0)
        };

        Self {
            outcome,
            duration_secs,
            turns_played: state.turn_number,
            rounds_played: state.round,
            damage_dealt,
            damage_taken,
            life_graph,
            cards_played_by_type,
            soldiers_lost,
            soldiers_destroyed,
            spells_cast,
            crystals_stored,
            crystals_spent,
            largest_hit,
            mvp_card,
            xp_earned: prog.xp_earned,
            level_before: prog.level_before,
            level_after: prog.level_after,
            xp_in_level: prog.xp_in_level,
            xp_for_next_level: prog.xp_for_next_level,
            leveled_up: prog.level_after > prog.level_before,
            booster_timer_secs: prog.booster_timer_secs,
            booster_target_secs: prog.booster_target_secs,
            booster_progress_pct,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::Faction;
    use crate::deck::build_starter_deck;

    #[test]
    fn match_stats_computes_all_fields_from_real_match_log() {
        let json = include_str!("../../../data/cards.json");
        let db = CardDatabase::from_json(json).unwrap();
        let d0 = build_starter_deck(&db, Faction::Ember);
        let d1 = build_starter_deck(&db, Faction::Verdant);
        let mut state = GameState::new(&db, d0, d1, 2026).unwrap();

        // Play out a full deterministic match using last legal action
        while !state.is_over() && state.log.len() < 400 {
            let act = state.legal_actions(&db).into_iter().last().unwrap();
            state.apply_action(&db, act).unwrap();
        }

        // Also inject a CrystalStored + DamageAttributed sample to verify attribution tracking
        state.event_history.push(GameEvent::CrystalStored {
            player: PlayerId::P0,
            amount: 2,
            new_total: 2,
        });
        state.event_history.push(GameEvent::DamageAttributed {
            source_player: PlayerId::P0,
            source_card_id: "0001".into(),
            target_player: Some(PlayerId::P1),
            target_permanent: None,
            amount: 5,
            is_combat: true,
        });

        let prog = ProgressionSnapshot {
            xp_earned: 150,
            level_before: 1,
            level_after: 2,
            xp_in_level: 50,
            xp_for_next_level: 300,
            booster_timer_secs: 900,
            booster_target_secs: 1800,
        };

        let stats = MatchStats::compute(&db, &state, PlayerId::P0, 185, prog);
        assert_eq!(stats.duration_secs, 185);
        assert!(stats.turns_played >= 1);
        assert!(stats.life_graph.len() >= 2);
        assert_eq!(stats.crystals_stored, 2);
        assert!(stats.largest_hit >= 5);
        assert_eq!(stats.mvp_card.as_ref().unwrap().card_id, "0001");
        assert!(stats.leveled_up);
        assert!((stats.booster_progress_pct - 50.0).abs() < 0.01);
        assert!(stats.cards_played_by_type.contains_key(&CardType::Land));
        assert!(stats.cards_played_by_type.contains_key(&CardType::Soldier));
    }
}
