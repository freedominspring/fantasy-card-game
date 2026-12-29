//! Headless self-play simulation harness for:
//! 1. Faction win-rate balance reporting (both baseline and AI-constructed decks, flagging outside 45–55%).
//! 2. Dual-faction pair round-robin balance reporting.
//! 3. Randomized starter-deck balance reporting.
//! 4. Proving that Determinized MCTS (`Hard`) beats the `Easy` heuristic AI by a clear margin.

use crate::deckbuilder::build_constructed_deck;
use crate::mcts::{choose_action, MctsConfig};
use fcg_core::card::{CardDatabase, Faction};
use fcg_core::deck::build_starter_deck;
use fcg_core::rng::GameRng;
use fcg_core::state::{GameResult, GameState, PlayerId};
use std::collections::HashMap;

/// Summary of one faction's win rate in a round-robin balance simulation.
#[derive(Debug, Clone)]
pub struct FactionBalanceRow {
    pub faction: Faction,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub win_rate: f64,
    pub ci95_half_width: f64,
    pub flagged_outside_45_55: bool,
}

/// Summary of one dual-faction pair's win rate in a round-robin simulation.
#[derive(Debug, Clone)]
pub struct PairBalanceRow {
    pub factions: (Faction, Faction),
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub win_rate: f64,
}

/// Per-card attribution from a constructed balance run.
#[derive(Debug, Clone)]
pub struct CardAttribution {
    pub card_id: String,
    pub name: String,
    pub games_played: u32,
    pub wins: u32,
    pub win_rate: f64,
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

/// Play a round-robin over an arbitrary list of decks in parallel across available CPU cores.
/// Returns `(wins, losses, draws)` per deck index.
pub fn run_parallel_round_robin(
    db: &CardDatabase,
    decks: &[Vec<String>],
    games_per_pair: u32,
    cfg: MctsConfig,
    base_seed: u64,
) -> (Vec<u32>, Vec<u32>, Vec<u32>) {
    let n = decks.len();
    let mut jobs: Vec<(usize, usize, u64)> = Vec::new();
    let mut seed = base_seed;
    for i in 0..n {
        for j in (i + 1)..n {
            for g in 0..games_per_pair {
                seed += 1;
                if g % 2 == 0 {
                    jobs.push((i, j, seed));
                } else {
                    jobs.push((j, i, seed));
                }
            }
        }
    }

    let num_threads = std::thread::available_parallelism()
        .map(|p| p.get())
        .unwrap_or(4)
        .min(jobs.len().max(1));

    let chunk_size = jobs.len().div_ceil(num_threads);
    let mut wins = vec![0u32; n];
    let mut losses = vec![0u32; n];
    let mut draws = vec![0u32; n];

    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(num_threads);
        for chunk in jobs.chunks(chunk_size.max(1)) {
            handles.push(s.spawn(move || {
                let mut w = vec![0u32; n];
                let mut l = vec![0u32; n];
                let mut d = vec![0u32; n];
                for &(idx0, idx1, jseed) in chunk {
                    match play_match(
                        db,
                        decks[idx0].clone(),
                        decks[idx1].clone(),
                        cfg,
                        cfg,
                        jseed,
                    )
                    .0
                    {
                        Some(GameResult::Winner(PlayerId::P0)) => {
                            w[idx0] += 1;
                            l[idx1] += 1;
                        }
                        Some(GameResult::Winner(PlayerId::P1)) => {
                            w[idx1] += 1;
                            l[idx0] += 1;
                        }
                        _ => {
                            d[idx0] += 1;
                            d[idx1] += 1;
                        }
                    }
                }
                (w, l, d)
            }));
        }
        for h in handles {
            let (w, l, d) = h.join().expect("worker thread panicked");
            for i in 0..n {
                wins[i] += w[i];
                losses[i] += l[i];
                draws[i] += d[i];
            }
        }
    });

    (wins, losses, draws)
}

fn ci95_half_width(wr: f64, total: f64) -> f64 {
    if total <= 0.0 {
        return 0.0;
    }
    1.96 * (wr * (1.0 - wr) / total).sqrt()
}

/// Run a round-robin self-play balance check across all 5 factions using
/// the baseline lowest-ID mono-faction decks.
pub fn run_faction_balance_report(
    db: &CardDatabase,
    games_per_pair: u32,
    cfg: MctsConfig,
    base_seed: u64,
) -> Vec<FactionBalanceRow> {
    let decks: Vec<Vec<String>> = Faction::FIVE
        .iter()
        .map(|&f| build_starter_deck(db, f))
        .collect();
    let (wins, losses, draws) =
        run_parallel_round_robin(db, &decks, games_per_pair, cfg, base_seed);
    build_faction_rows(&wins, &losses, &draws)
}

/// Run a fair round-robin balance check across all 5 factions using
/// AI-constructed decks (17 lands, optimal curve, best-in-slot soldiers/spells/relics).
pub fn run_constructed_faction_balance(
    db: &CardDatabase,
    games_per_pair: u32,
    cfg: MctsConfig,
    base_seed: u64,
) -> (Vec<FactionBalanceRow>, Vec<(Faction, Vec<String>)>) {
    let decks: Vec<Vec<String>> = Faction::FIVE
        .iter()
        .map(|&f| build_constructed_deck(db, &[f]))
        .collect();
    let (wins, losses, draws) =
        run_parallel_round_robin(db, &decks, games_per_pair, cfg, base_seed);
    let rows = build_faction_rows(&wins, &losses, &draws);
    let tagged = Faction::FIVE.into_iter().zip(decks).collect();
    (rows, tagged)
}

/// Run a round-robin across all 10 dual-faction pairs using AI-constructed dual-faction decks.
pub fn run_pair_balance_report(
    db: &CardDatabase,
    games_per_pair: u32,
    cfg: MctsConfig,
    base_seed: u64,
) -> Vec<PairBalanceRow> {
    let mut pairs = Vec::with_capacity(10);
    let mut decks = Vec::with_capacity(10);
    for i in 0..5 {
        for j in (i + 1)..5 {
            let pair = (Faction::FIVE[i], Faction::FIVE[j]);
            pairs.push(pair);
            decks.push(build_constructed_deck(db, &[pair.0, pair.1]));
        }
    }
    let (wins, losses, draws) =
        run_parallel_round_robin(db, &decks, games_per_pair, cfg, base_seed);
    pairs
        .into_iter()
        .enumerate()
        .map(|(i, factions)| {
            let total = (wins[i] + losses[i] + draws[i]).max(1) as f64;
            let wr = (wins[i] as f64 + 0.5 * draws[i] as f64) / total;
            PairBalanceRow {
                factions,
                wins: wins[i],
                losses: losses[i],
                draws: draws[i],
                win_rate: wr,
            }
        })
        .collect()
}

/// Summarize unique non-basic cards in a deck with copy counts for diagnostic reporting.
pub fn summarize_deck_cards(db: &CardDatabase, deck: &[String]) -> Vec<(String, String, usize)> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for id in deck {
        *counts.entry(id.as_str()).or_insert(0) += 1;
    }
    let mut out: Vec<(String, String, usize)> = counts
        .into_iter()
        .filter_map(|(id, cnt)| {
            let c = db.get(id)?;
            if c.is_basic_land() {
                return None;
            }
            Some((c.id.clone(), c.name.clone(), cnt))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn build_faction_rows(wins: &[u32], losses: &[u32], draws: &[u32]) -> Vec<FactionBalanceRow> {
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
                ci95_half_width: ci95_half_width(wr, total),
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
