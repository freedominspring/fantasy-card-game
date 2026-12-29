//! Headless self-play simulation harness for:
//! 1. Faction win-rate balance reporting (flagging any faction outside 45–55%).
//! 2. Proving that Determinized MCTS (`Hard`) beats the `Easy` heuristic AI by a clear margin.

use crate::mcts::{choose_action, MctsConfig};
use fcg_core::card::{CardDatabase, Faction};
use fcg_core::deck::build_starter_deck;
use fcg_core::rng::GameRng;
use fcg_core::state::{GameResult, GameState, PlayerId};

/// Summary of one faction's win rate in a round-robin balance simulation.
#[derive(Debug, Clone)]
pub struct FactionBalanceRow {
    pub faction: Faction,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub win_rate: f64,
    pub flagged_outside_45_55: bool,
}

/// Play a single headless match between `cfg0` (P0) and `cfg1` (P1) with deterministic seed.
pub fn play_match(
    db: &CardDatabase,
    deck0: Vec<String>,
    deck1: Vec<String>,
    cfg0: MctsConfig,
    cfg1: MctsConfig,
    seed: u64,
) -> (Option<GameResult>, u32) {
    let mut state = GameState::new(db, deck0, deck1, seed).expect("Valid 40-card decks");
    let mut rng0 = GameRng::new(seed ^ 0xA5A5_1234);
    let mut rng1 = GameRng::new(seed ^ 0x5A5A_5678);

    let max_actions = 500;
    while !state.is_over() && state.log.len() < max_actions {
        let act = match state.priority_player {
            PlayerId::P0 => choose_action(db, &state, cfg0, &mut rng0),
            PlayerId::P1 => choose_action(db, &state, cfg1, &mut rng1),
        };
        if state.apply_action(db, act).is_err() {
            break;
        }
    }
    (state.result, state.round)
}

/// Run a round-robin self-play balance check across all 5 factions,
/// playing `games_per_pair` games for every ordered pair of distinct factions.
pub fn run_faction_balance_report(
    db: &CardDatabase,
    games_per_pair: u32,
    cfg: MctsConfig,
    base_seed: u64,
) -> Vec<FactionBalanceRow> {
    let decks: Vec<(Faction, Vec<String>)> = Faction::FIVE
        .iter()
        .map(|&f| (f, build_starter_deck(db, f)))
        .collect();

    let mut wins = [0u32; 5];
    let mut losses = [0u32; 5];
    let mut draws = [0u32; 5];
    let mut seed = base_seed;

    for i in 0..5 {
        for j in (i + 1)..5 {
            for g in 0..games_per_pair {
                seed += 1;
                // Alternate seating so P0/P1 order is balanced
                let (d0, d1, idx0, idx1) = if g % 2 == 0 {
                    (decks[i].1.clone(), decks[j].1.clone(), i, j)
                } else {
                    (decks[j].1.clone(), decks[i].1.clone(), j, i)
                };
                match play_match(db, d0, d1, cfg, cfg, seed).0 {
                    Some(GameResult::Winner(PlayerId::P0)) => {
                        wins[idx0] += 1;
                        losses[idx1] += 1;
                    }
                    Some(GameResult::Winner(PlayerId::P1)) => {
                        wins[idx1] += 1;
                        losses[idx0] += 1;
                    }
                    _ => {
                        draws[idx0] += 1;
                        draws[idx1] += 1;
                    }
                }
            }
        }
    }

    (0..5)
        .map(|i| {
            let total = (wins[i] + losses[i] + draws[i]).max(1) as f64;
            let wr = (wins[i] as f64 + 0.5 * draws[i] as f64) / total;
            FactionBalanceRow {
                faction: Faction::FIVE[i],
                wins: wins[i],
                losses: losses[i],
                draws: draws[i],
                win_rate: wr,
                flagged_outside_45_55: !(0.45..=0.55).contains(&wr),
            }
        })
        .collect()
}

/// Benchmark summary comparing Hard Determinized MCTS vs. Easy Heuristic AI.
#[derive(Debug, Clone)]
pub struct AiStrengthReport {
    pub games: u32,
    pub mcts_wins: u32,
    pub heuristic_wins: u32,
    pub draws: u32,
    pub mcts_win_rate: f64,
}

/// Pit Determinized MCTS (`hard_cfg`) against Heuristic (`easy_cfg`) across symmetric
/// mirror & cross-faction matchups, alternating who plays P0 vs P1.
pub fn run_mcts_vs_heuristic_benchmark(
    db: &CardDatabase,
    games: u32,
    hard_cfg: MctsConfig,
    easy_cfg: MctsConfig,
    base_seed: u64,
) -> AiStrengthReport {
    let mut mcts_wins = 0u32;
    let mut heuristic_wins = 0u32;
    let mut draws = 0u32;

    for g in 0..games {
        let f = Faction::FIVE[(g as usize) % 5];
        let deck = build_starter_deck(db, f);
        let mcts_is_p0 = g % 2 == 0;
        let (cfg0, cfg1) = if mcts_is_p0 {
            (hard_cfg, easy_cfg)
        } else {
            (easy_cfg, hard_cfg)
        };
        let (res, _) = play_match(db, deck.clone(), deck, cfg0, cfg1, base_seed + g as u64);
        match res {
            Some(GameResult::Winner(PlayerId::P0)) => {
                if mcts_is_p0 {
                    mcts_wins += 1;
                } else {
                    heuristic_wins += 1;
                }
            }
            Some(GameResult::Winner(PlayerId::P1)) => {
                if mcts_is_p0 {
                    heuristic_wins += 1;
                } else {
                    mcts_wins += 1;
                }
            }
            _ => draws += 1,
        }
    }

    let wr = (mcts_wins as f64 + 0.5 * draws as f64) / games.max(1) as f64;
    AiStrengthReport {
        games,
        mcts_wins,
        heuristic_wins,
        draws,
        mcts_win_rate: wr,
    }
}
