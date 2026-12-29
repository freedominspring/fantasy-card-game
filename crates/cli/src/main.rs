//! Fantasy Card Game CLI — seeded duels, faction balance reports, MCTS benchmarks, and 10-year supply sims.

use fcg_ai::{
    choose_action, run_faction_balance_report, run_mcts_vs_heuristic_benchmark, Difficulty,
    MctsConfig,
};
use fcg_core::card::{CardDatabase, Faction};
use fcg_core::deck::build_starter_deck;
use fcg_core::rng::GameRng;
use fcg_core::state::GameState;
use fcg_progression::booster::simulate_set_exhaustion;
use fcg_progression::collection::DeviceCollection;
use fcg_progression::starter::generate_starter_deck;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("duel");

    let json = include_str!("../../../data/cards.json");
    let db = CardDatabase::from_json(json).expect("Failed to load data/cards.json");

    match cmd {
        "balance" => {
            let games_per_pair: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(20);
            println!(
                "Running 5-faction round-robin balance report ({} games/pair = {} total matches)...",
                games_per_pair,
                games_per_pair * 10
            );
            let cfg = MctsConfig::for_difficulty(Difficulty::Easy);
            let rows = run_faction_balance_report(&db, games_per_pair, cfg, 4242);
            for r in &rows {
                let flag = if r.flagged_outside_45_55 {
                    " [FLAG: outside 45-55%]"
                } else {
                    " [OK]"
                };
                println!(
                    "  {:<8} | W:{:3} L:{:3} D:{:2} | Win rate: {:5.1}%{}",
                    format!("{:?}", r.faction),
                    r.wins,
                    r.losses,
                    r.draws,
                    r.win_rate * 100.0,
                    flag
                );
            }
        }
        "mcts-bench" => {
            let games: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10);
            let iters: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(60);
            println!(
                "Running Hard Determinized MCTS ({} iters) vs. Easy Heuristic across {} mirror matches...",
                iters, games
            );
            let hard = MctsConfig::deterministic(Difficulty::Hard, iters, 10);
            let easy = MctsConfig::for_difficulty(Difficulty::Easy);
            let rep = run_mcts_vs_heuristic_benchmark(&db, games, hard, easy, 7777);
            println!(
                "  MCTS Hard: {} W - {} L - {} D ({:.1}% win rate)",
                rep.mcts_wins,
                rep.heuristic_wins,
                rep.draws,
                rep.mcts_win_rate * 100.0
            );
        }
        "starter-balance" => {
            let num_decks: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10);
            println!(
                "Generating {} randomized starter decks and running round-robin AI self-play...",
                num_decks
            );
            let mut decks = Vec::with_capacity(num_decks);
            for i in 0..num_decks {
                let mut col = DeviceCollection::new(format!("starter-{}", i));
                let g = generate_starter_deck(&db, &mut col, "base-01", 5000 + i as u64)
                    .expect("Valid starter deck");
                decks.push(g);
            }
            let cfg = MctsConfig::for_difficulty(Difficulty::Easy);
            let mut wins = vec![0u32; num_decks];
            let mut games = vec![0u32; num_decks];
            let mut seed = 9000u64;
            for i in 0..num_decks {
                for j in (i + 1)..num_decks {
                    for swap in [false, true] {
                        seed += 1;
                        let (a, b) = if swap { (j, i) } else { (i, j) };
                        let (res, _) = fcg_ai::play_match(
                            &db,
                            decks[a].card_ids.clone(),
                            decks[b].card_ids.clone(),
                            cfg,
                            cfg,
                            seed,
                        );
                        games[a] += 1;
                        games[b] += 1;
                        if let Some(fcg_core::state::GameResult::Winner(w)) = res {
                            if w == fcg_core::state::PlayerId::P0 {
                                wins[a] += 1;
                            } else {
                                wins[b] += 1;
                            }
                        }
                    }
                }
            }
            let mut rates: Vec<f64> = (0..num_decks)
                .map(|i| wins[i] as f64 / games[i].max(1) as f64)
                .collect();
            rates.sort_by(|a, b| a.partial_cmp(b).unwrap());
            for (i, d) in decks.iter().enumerate() {
                println!(
                    "  Starter #{:02} ({:?}, power={:.1}): {}/{} ({:.1}%)",
                    i,
                    d.factions,
                    d.power_score,
                    wins[i],
                    games[i],
                    100.0 * wins[i] as f64 / games[i].max(1) as f64
                );
            }
            println!(
                "  Starter deck win-rate spread: min={:.1}%, median={:.1}%, max={:.1}%",
                rates.first().unwrap_or(&0.0) * 100.0,
                rates[rates.len() / 2] * 100.0,
                rates.last().unwrap_or(&0.0) * 100.0
            );
        }
        "supply-sim" => {
            let rep = simulate_set_exhaustion(&db, 1.0, 2026);
            println!(
                "10-Year Supply Simulation (1 hr/day, 14-card packs every 30 min):
  Total non-basic supply: {}
  Total boosters opened: {}
  Play boosters needed: {}
  Years to run dry: {:.2} yrs",
                rep.total_non_basic_supply,
                rep.total_boosters_opened,
                rep.play_boosters_needed,
                rep.years_to_exhaustion
            );
        }
        _ => {
            let seed: u64 = args
                .get(2)
                .or_else(|| args.get(1))
                .and_then(|s| s.parse().ok())
                .unwrap_or(2026);
            let deck0 = build_starter_deck(&db, Faction::Ember);
            let deck1 = build_starter_deck(&db, Faction::Verdant);
            let mut state = GameState::new(&db, deck0, deck1, seed).expect("Valid decks");
            let mut rng = GameRng::new(seed ^ 0xBEEF);
            let cfg = MctsConfig::deterministic(Difficulty::Normal, 30, 6);
            println!(
                "Loaded {} cards. Running seeded Normal MCTS vs. Normal MCTS duel (seed={}): Ember vs. Verdant",
                db.len(),
                seed
            );
            while !state.is_over() && state.log.len() < 500 {
                let act = choose_action(&db, &state, cfg, &mut rng);
                state.apply_action(&db, act).expect("Legal AI action");
            }
            println!(
                "Finished in {} rounds ({} actions): {:?} (P0 life={}, P1 life={})",
                state.round,
                state.log.len(),
                state.result,
                state.players[0].life,
                state.players[1].life
            );
        }
    }
}
