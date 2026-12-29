//! Rich multi-factor board evaluation function for heuristic and MCTS AI.
//!
//! Evaluates:
//! - Terminal win / loss / draw
//! - Non-linear life total (danger bonus below 6 life)
//! - Board presence (effective Attack/Health, keyword values, attached Gear, Ready tempo)
//! - Card advantage (hand size + deck safety)
//! - Mana / Essence development (Land count up to curve)
//! - Crystal charges & Night synergy

use fcg_core::card::{CardDatabase, CardType, Faction, Keyword};
use fcg_core::state::{GameResult, GameState, PlayerId, TimeOfDay};

/// Evaluate `state` from `perspective`'s point of view.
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

    // 1. Life total (non-linear pressure near 0)
    let mut score = (me.life as f64 - opp.life as f64) * 3.2;
    if me.life <= 6 {
        score -= (7 - me.life) as f64 * 4.0;
    }
    if opp.life <= 6 {
        score += (7 - opp.life) as f64 * 4.0;
    }

    // 2. Card advantage & Crystal reserve
    score += (me.hand.len() as f64 - opp.hand.len() as f64) * 2.4;
    score += (me.crystals as f64 - opp.crystals as f64) * 1.4;
    if me.deck.len() <= 3 {
        score -= 8.0;
    }
    if opp.deck.len() <= 3 {
        score += 8.0;
    }

    // 3. Board presence, keywords, Gear, and mana curve
    let mut my_lands = 0u32;
    let mut opp_lands = 0u32;
    let mut my_atk_sum = 0i32;
    let mut opp_atk_sum = 0i32;

    for p in &state.permanents {
        let sign = if p.controller == perspective {
            1.0
        } else {
            -1.0
        };
        match p.card_type {
            CardType::Land => {
                if p.controller == perspective {
                    my_lands += 1;
                } else {
                    opp_lands += 1;
                }
                let land_val = if !p.tapped { 2.2 } else { 1.9 };
                score += sign * land_val;
            }
            CardType::Relic => {
                let attached_bonus = if p.attached_to.is_some() { 1.5 } else { 0.0 };
                score += sign * (2.6 + attached_bonus);
            }
            CardType::Soldier => {
                let (atk, hp) = state.effective_stats(db, p.id);
                let rem_hp = (hp - p.damage).max(1);
                if p.controller == perspective {
                    my_atk_sum += atk;
                } else {
                    opp_atk_sum += atk;
                }

                let mut kw_val = 0.0;
                for kw in [
                    Keyword::Skyborne,
                    Keyword::Lookout,
                    Keyword::Vanguard,
                    Keyword::Twinblow,
                    Keyword::Rush,
                    Keyword::Siphon,
                    Keyword::Overwhelm,
                    Keyword::Duelist,
                    Keyword::Nightveil,
                    Keyword::Nimble,
                    Keyword::Mend,
                    Keyword::Bulwark,
                ] {
                    if state.has_keyword(db, p.id, kw) {
                        kw_val += match kw {
                            Keyword::Twinblow => 3.5,
                            Keyword::Skyborne | Keyword::Vanguard | Keyword::Siphon => 2.0,
                            Keyword::Nightveil | Keyword::Overwhelm | Keyword::Mend => 1.5,
                            Keyword::Duelist | Keyword::Nimble | Keyword::Rush => 1.1,
                            Keyword::Lookout | Keyword::Bulwark => 0.8,
                        };
                    }
                }

                let tempo = if !p.tapped && !p.summoning_sick && p.cant_attack_or_block_turns == 0 {
                    0.9
                } else if p.cant_attack_or_block_turns > 0 {
                    -1.2
                } else {
                    0.0
                };

                // Night synergy bonus for Shadow soldiers
                let night_bonus = if state.time_of_day == TimeOfDay::Night
                    && p.factions.contains(&Faction::Shadow)
                {
                    0.6
                } else {
                    0.0
                };

                score +=
                    sign * (atk as f64 * 2.4 + rem_hp as f64 * 1.7 + kw_val + tempo + night_bonus);
            }
            CardType::Spell => {}
        }
    }

    // Diminishing returns on excess lands past 6
    let land_diff = (my_lands.min(6) as f64) - (opp_lands.min(6) as f64);
    score += land_diff * 1.2;

    // Lethal threat awareness
    if my_atk_sum >= opp.life && opp.life > 0 {
        score += 6.0;
    }
    if opp_atk_sum >= me.life && me.life > 0 {
        score -= 6.0;
    }

    score
}

/// Squash an evaluation score into a smooth win-probability estimate in `[0.0, 1.0]`
/// for MCTS backpropagation.
pub fn eval_to_win_prob(score: f64) -> f64 {
    if score >= 9_000.0 {
        return 1.0;
    }
    if score <= -9_000.0 {
        return 0.0;
    }
    1.0 / (1.0 + (-score / 18.0).exp())
}
