//! Determinized Monte Carlo Tree Search (Information Set MCTS) AI opponent.
//!
//! Because card games have hidden information (the opponent's hand and both decks),
//! standard MCTS would cheat if it read the real hidden cards. Instead, before each
//! rollout we **determinize**: we pool the opponent's unseen hand + deck cards and
//! shuffle them with a fresh RNG seed, then run UCB1 tree selection + guided rollout
//! + board evaluation cutoff, accumulating statistics over the root legal actions.

use crate::eval::{eval_to_win_prob, evaluate_state};
use fcg_core::card::{CardDatabase, CardType};
use fcg_core::rng::GameRng;
use fcg_core::state::{Action, GameResult, GameState, Phase, PlayerId};
use std::time::{Duration, Instant};

/// AI difficulty levels with phone-friendly per-move budgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Difficulty {
    /// Fast 1-ply heuristic opponent (0ms search overhead).
    Easy,
    /// Determinized MCTS with moderate search (~80 iterations, 120ms budget).
    Normal,
    /// Deep Determinized MCTS (~240 iterations, 350ms phone-friendly budget).
    Hard,
}

/// Configuration controlling MCTS search depth, iterations, and wall-clock time budget.
#[derive(Debug, Clone, Copy)]
pub struct MctsConfig {
    pub difficulty: Difficulty,
    pub max_iterations: usize,
    pub rollout_depth: usize,
    pub time_budget_ms: Option<u64>,
    pub exploration_c: f64,
}

impl MctsConfig {
    pub fn for_difficulty(difficulty: Difficulty) -> Self {
        match difficulty {
            Difficulty::Easy => Self {
                difficulty,
                max_iterations: 0,
                rollout_depth: 0,
                time_budget_ms: None,
                exploration_c: 1.414,
            },
            Difficulty::Normal => Self {
                difficulty,
                max_iterations: 80,
                rollout_depth: 8,
                time_budget_ms: Some(120),
                exploration_c: 1.414,
            },
            Difficulty::Hard => Self {
                difficulty,
                max_iterations: 220,
                rollout_depth: 12,
                time_budget_ms: Some(350),
                exploration_c: 1.414,
            },
        }
    }

    /// Deterministic iteration-capped config (no wall-clock jitter) for reproducible tests.
    pub fn deterministic(difficulty: Difficulty, iterations: usize, rollout_depth: usize) -> Self {
        Self {
            difficulty,
            max_iterations: iterations,
            rollout_depth,
            time_budget_ms: None,
            exploration_c: 1.414,
        }
    }
}

/// A free equip can otherwise keep the AI swapping a single item forever.
/// Reconsider each item after the next non-equip action changes the board.
/// This policy never restricts legal moves for a human player.
fn candidate_actions(db: &CardDatabase, state: &GameState) -> Vec<Action> {
    let mut actions = state.legal_actions(db);
    // A short rollout can value retaining a basic land in hand more than
    // developing mana, especially if no soldier can be played this turn.
    // Don't pass a build phase while a free basic land drop is available.
    if actions.iter().any(|action| match action {
        Action::PlayLand { hand_index } => db
            .get(&state.player(state.priority_player).hand[*hand_index])
            .is_some_and(|def| def.is_basic_land()),
        _ => false,
    }) {
        actions.retain(|act| !matches!(act, Action::PassPriority));
    }
    for entry in state.log.iter().rev() {
        let Action::EquipGear { gear_id, .. } = entry.action else {
            break;
        };
        if entry.actor != state.priority_player || entry.phase != state.phase {
            break;
        }
        let Some(gear) = state.permanent(gear_id).and_then(|p| db.get(&p.card_id)) else {
            continue;
        };
        if state.effective_equip_cost(db, entry.actor, gear.equip_cost.unwrap_or(0)) == 0 {
            actions.retain(
                |act| !matches!(act, Action::EquipGear {gear_id: id, ..} if *id == gear_id),
            );
        }
    }
    actions
}

/// Fast 1-ply heuristic policy (used by `Difficulty::Easy` and as the smart rollout policy).
pub fn choose_heuristic_action(db: &CardDatabase, state: &GameState) -> Action {
    best_heuristic(db, state, candidate_actions(db, state))
}

fn best_heuristic(db: &CardDatabase, state: &GameState, legal: Vec<Action>) -> Action {
    if legal.len() <= 1 {
        return legal.into_iter().next().unwrap_or(Action::PassPriority);
    }

    let mut best_action = legal[0].clone();
    let mut best_score = f64::NEG_INFINITY;

    for act in legal {
        if let Some(mut score) = action_score(db, state, &act) {
            match act {
                Action::PlayLand { .. } => score += 3.5,
                Action::PlaySoldier { .. } => score += 1.2,
                Action::EquipGear { .. } => score += 0.3,
                Action::PassPriority => score -= 0.15,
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

/// Give the Easy policy, search priors and rollouts the same view of an
/// action. A declaration alone only taps attackers. Without projecting
/// damage even lethal attacks can look worse than passing.
fn action_score(db: &CardDatabase, state: &GameState, action: &Action) -> Option<f64> {
    let mut sim = state.clone();
    sim.apply_action(db, action.clone()).ok()?;
    if matches!(action, Action::DeclareAttackers { .. }) {
        project_combat(db, &mut sim);
    }
    Some(evaluate_state(db, &sim, state.priority_player))
}

/// Estimate damage with one legal blocker per attacker and no extra Replies.
fn project_combat(db: &CardDatabase, sim: &mut GameState) {
    // At most two response windows before damage, plus the initial
    // attacker response and defender's block declaration.
    for _ in 0..4 {
        if sim.phase != Phase::BattleDeclareBlockers || sim.is_over() {
            break;
        }
        let action = if sim.priority_player != sim.active_player && sim.combat.blockers.is_empty() {
            let mut assignments = Vec::new();
            for &attacker in &sim.combat.attackers {
                let blockers = sim.legal_blockers_for_attacker(db, sim.priority_player, attacker);
                if let Some(blocker) = blockers
                    .into_iter()
                    .find(|id| !assignments.iter().any(|(used, _)| used == id))
                {
                    assignments.push((blocker, attacker));
                }
            }
            Action::DeclareBlockers { assignments }
        } else {
            Action::PassPriority
        };
        if sim.apply_action(db, action).is_err() {
            break;
        }
    }
}

/// Fast epsilon-greedy rollout policy: 75% picks a top-scoring move, 25% explores.
fn choose_rollout_action(db: &CardDatabase, state: &GameState, rng: &mut GameRng) -> Action {
    let legal = candidate_actions(db, state);
    if legal.len() <= 1 {
        return legal.into_iter().next().unwrap_or(Action::PassPriority);
    }
    if rng.next_f64() < 0.25 {
        let idx = rng.gen_range(legal.len());
        return legal[idx].clone();
    }
    // Evaluate up to 6 sampled candidate actions for fast, smart rollouts
    let mut best = legal[0].clone();
    let mut best_score = f64::NEG_INFINITY;
    let step = (legal.len() / 6).max(1);
    for act in legal.iter().step_by(step) {
        if let Some(sc) = action_score(db, state, act) {
            if sc > best_score {
                best_score = sc;
                best = act.clone();
            }
        }
    }
    best
}

/// Determinize hidden information from `viewer`'s perspective:
/// shuffles the opponent's hidden hand and deck together, and shuffles `viewer`'s own deck,
/// so MCTS rollouts never peek at true hidden card order or opponent hand contents.
pub fn determinize(state: &GameState, viewer: PlayerId, rng: &mut GameRng) -> GameState {
    let mut det = state.clone();
    let opp = viewer.opponent();

    // Pool opponent's hidden hand + deck, shuffle, and re-deal same hand size
    let opp_hand_len = det.player(opp).hand.len();
    let mut hidden_pool = Vec::with_capacity(opp_hand_len + det.player(opp).deck.len());
    hidden_pool.append(&mut det.player_mut(opp).hand);
    hidden_pool.append(&mut det.player_mut(opp).deck);
    rng.shuffle(&mut hidden_pool);
    det.player_mut(opp).hand = hidden_pool.drain(..opp_hand_len).collect();
    det.player_mut(opp).deck = hidden_pool;

    // Shuffle viewer's own unseen deck order
    rng.shuffle(&mut det.player_mut(viewer).deck);
    // Give the determinized rollout a fresh RNG seed
    det.rng = GameRng::new(rng.next_u64());
    det
}

struct RootArm {
    action: Action,
    visits: u32,
    total_value: f64,
    prior: f64,
}

/// Choose the best action for `state.priority_player` using Determinized MCTS
/// (or fast heuristic for `Difficulty::Easy`).
pub fn choose_action(
    db: &CardDatabase,
    state: &GameState,
    config: MctsConfig,
    rng: &mut GameRng,
) -> Action {
    let legal = candidate_actions(db, state);
    // Rollouts evaluate only the board. Drop logs once at the root so every
    // simulated move avoids cloning a whole match and its private draw events.
    let mut root = state.clone();
    root.log.clear();
    root.events.clear();
    root.event_history.clear();
    let state = &root;
    if legal.len() <= 1 {
        return legal.into_iter().next().unwrap_or(Action::PassPriority);
    }
    if config.difficulty == Difficulty::Easy || config.max_iterations == 0 {
        return best_heuristic(db, state, legal);
    }

    let actor = state.priority_player;

    // Initialize root arms with heuristic priors (PUCT-style warm start)
    let mut arms: Vec<RootArm> = legal
        .into_iter()
        .map(|act| {
            let prior = action_score(db, state, &act).map_or(0., eval_to_win_prob);
            RootArm {
                action: act,
                visits: 0,
                total_value: 0.0,
                prior,
            }
        })
        .collect();

    // Don't end a turn with an empty army when a soldier improves our
    // board. Keep passing available for bad targets, responses and for
    // tactical decisions once we already have a defender.
    if state.phase == Phase::SecondBuild
        && state.stack.is_empty()
        && !state
            .permanents
            .iter()
            .any(|p| p.controller == actor && p.card_type == CardType::Soldier)
    {
        let current = eval_to_win_prob(evaluate_state(db, state, actor));
        if arms
            .iter()
            .any(|arm| matches!(arm.action, Action::PlaySoldier { .. }) && arm.prior > current)
        {
            arms.retain(|arm| !matches!(arm.action, Action::PassPriority));
        }
    }

    let deadline = config
        .time_budget_ms
        .map(|ms| Instant::now() + Duration::from_millis(ms));
    let mut total_visits = 0u32;

    for iter in 0..config.max_iterations {
        if let Some(dl) = deadline {
            if iter >= arms.len() && Instant::now() >= dl {
                break;
            }
        }

        // 1. Selection (UCB1 + prior bonus over root arms)
        let chosen_idx = if iter < arms.len() {
            iter
        } else {
            let ln_total = (total_visits.max(1) as f64).ln();
            arms.iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| {
                    let ua = ucb_score(a, ln_total, config.exploration_c);
                    let ub = ucb_score(b, ln_total, config.exploration_c);
                    ua.partial_cmp(&ub).unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(i, _)| i)
                .unwrap_or(0)
        };

        // 2. Determinize hidden info & apply root action
        let mut sim = determinize(state, actor, rng);
        if sim
            .apply_action(db, arms[chosen_idx].action.clone())
            .is_err()
        {
            arms[chosen_idx].visits += 1;
            total_visits += 1;
            continue;
        }

        // 3. Guided rollout for `rollout_depth` plies
        for _ in 0..config.rollout_depth {
            if sim.is_over() {
                break;
            }
            let next_act = choose_rollout_action(db, &sim, rng);
            if sim.apply_action(db, next_act).is_err() {
                break;
            }
        }

        // 4. Evaluate terminal or cutoff state and backpropagate win probability
        let value = match sim.result {
            Some(GameResult::Winner(w)) if w == actor => 1.0,
            Some(GameResult::Winner(_)) => 0.0,
            Some(GameResult::Draw) => 0.5,
            None => eval_to_win_prob(evaluate_state(db, &sim, actor)),
        };

        arms[chosen_idx].visits += 1;
        arms[chosen_idx].total_value += value;
        total_visits += 1;
    }

    // Pick arm with highest mean value (breaking ties by visit count)
    arms.into_iter()
        .max_by(|a, b| {
            let ma = if a.visits > 0 {
                a.total_value / a.visits as f64
            } else {
                a.prior
            };
            let mb = if b.visits > 0 {
                b.total_value / b.visits as f64
            } else {
                b.prior
            };
            ma.partial_cmp(&mb)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.visits.cmp(&b.visits))
        })
        .map(|a| a.action)
        .unwrap_or(Action::PassPriority)
}

fn ucb_score(arm: &RootArm, ln_total: f64, c: f64) -> f64 {
    if arm.visits == 0 {
        return f64::INFINITY;
    }
    let mean = arm.total_value / arm.visits as f64;
    let explore = c * (ln_total / arm.visits as f64).sqrt();
    let prior_nudge = 0.25 * arm.prior / (1.0 + arm.visits as f64);
    mean + explore + prior_nudge
}
