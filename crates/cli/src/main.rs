//! Fantasy Card Game CLI — plays a seeded AI vs. AI match and prints the log.

use fcg_ai::choose_heuristic_action;
use fcg_core::card::{CardDatabase, Faction};
use fcg_core::deck::build_starter_deck;
use fcg_core::state::GameState;

fn main() {
    let seed: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(2026);

    let json = include_str!("../../../data/cards.json");
    let db = CardDatabase::from_json(json).expect("Failed to load cards.json");
    println!("Loaded {} unique cards from {}", db.len(), db.set_name);

    let deck0 = build_starter_deck(&db, Faction::Ember);
    let deck1 = build_starter_deck(&db, Faction::Verdant);

    let mut state = GameState::new(&db, deck0, deck1, seed).expect("Valid starter decks");
    println!(
        "Starting seeded AI vs. AI match (seed={}, first={:?}): Ember vs. Verdant",
        seed, state.active_player
    );

    let max_actions = 600;
    while !state.is_over() && state.log.len() < max_actions {
        let action = choose_heuristic_action(&db, &state);
        state
            .apply_action(&db, action)
            .expect("AI must only submit legal actions");
    }

    println!(
        "
--- Match Action Log ({} actions) ---",
        state.log.len()
    );
    for entry in state.log.iter().take(40) {
        println!(
            "[#{:03} T{:02} {:?}] {:?}: {:?}",
            entry.seq, entry.turn, entry.phase, entry.actor, entry.action
        );
    }
    if state.log.len() > 40 {
        println!("... ({} more actions omitted) ...", state.log.len() - 40);
    }
    println!(
        "
Result: {:?} after {} rounds (P0 life={}, P1 life={})",
        state.result, state.round, state.players[0].life, state.players[1].life
    );
}
