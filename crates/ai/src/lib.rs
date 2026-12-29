//! AI opponents for Fantasy Card Game.
//!
//! v0.1.0 ships with a fast board-evaluation heuristic opponent used by the CLI.
//! Determinized MCTS (Information Set MCTS), difficulty tiers, and campaign
//! deck-building are added in the dedicated AI milestone.

use fcg_core::card::{CardDatabase, CardType};
use fcg_core::state::{Action, GameResult, GameState, PlayerId};

/// Evaluate `state` from `perspective`'s point of view (positive = winning).
pub fn evaluate_state(db: &CardDatabase, state: &GameState, perspective: PlayerId) -> f64 {
    if let Some(res) = state.result {
        return match res {
            GameResult::Winner(w) if w == perspective => 10_000.0,
            GameResult::Winner(_) => -10_000.0,
            GameResult::Draw => 0.0,
        };
    }

    let me = state.player(perspective);
    let opp = state.player(perspective.opponent());

    // Life score (non-linear danger below 6 life)
    let life_score = (me.life as f64 - opp.life as f64) * 3.0
        + if me.life <= 5 { -12.0 } else { 0.0 }
        + if opp.life <= 5 { 12.0 } else { 0.0 };

    // Card advantage
    let card_score = (me.hand.len() as f64 - opp.hand.len() as f64) * 2.5;

    // Board + mana presence
    let mut board_score = 0.0;
    for p in &state.permanents {
        let sign = if p.controller == perspective {
            1.0
        } else {
            -1.0
        };
        match p.card_type {
            CardType::Land => board_score += sign * 2.0,
            CardType::Relic => board_score += sign * 2.5,
            CardType::Soldier => {
                let (atk, hp) = state.effective_stats(db, p.id);
                let kw_bonus = p.keywords.len() as f64 * 1.5;
                let ready_bonus = if !p.tapped { 0.6 } else { 0.0 };
                board_score += sign * (atk as f64 * 2.2 + hp as f64 * 1.6 + kw_bonus + ready_bonus);
            }
            CardType::Spell => {}
        }
    }

    life_score + card_score + board_score
}

/// Choose a strong move using 1-ply lookahead over `GameState::legal_actions`.
pub fn choose_heuristic_action(db: &CardDatabase, state: &GameState) -> Action {
    let legal = state.legal_actions(db);
    if legal.len() <= 1 {
        return legal.into_iter().next().unwrap_or(Action::PassPriority);
    }

    let actor = state.priority_player;
    let mut best_action = legal[0].clone();
    let mut best_score = f64::NEG_INFINITY;

    for act in legal {
        let mut sim = state.clone();
        if sim.apply_action(db, act.clone()).is_ok() {
            let mut score = evaluate_state(db, &sim, actor);
            // Slight bonus for developing Lands and playing cards rather than idling
            match act {
                Action::PlayLand { .. } => score += 4.0,
                Action::PlaySoldier { .. } => score += 1.5,
                Action::EquipGear { .. } => score += 1.2,
                Action::PassPriority => score -= 0.1,
                _ => {}
            }
            if score > best_score {
                best_score = score;
                best_action = act;
            }
        }
    }

    best_action
}
