//! Smart Determinized MCTS (Information Set MCTS) & heuristic AI opponents,
//! constructed & campaign deck-building, and parallel headless self-play balance simulation.

pub mod campaign_decks;
pub mod deckbuilder;
pub mod eval;
pub mod mcts;
pub mod sim;

pub use campaign_decks::build_campaign_opponent_deck;
pub use deckbuilder::{build_constructed_deck, score_card_for_constructed};
pub use eval::evaluate_state;
pub use mcts::{choose_action, choose_heuristic_action, determinize, Difficulty, MctsConfig};
pub use sim::{
    play_match, run_constructed_faction_balance, run_faction_balance_report,
    run_mcts_vs_heuristic_benchmark, run_pair_balance_report, run_parallel_round_robin,
    summarize_deck_cards, AiStrengthReport, CardAttribution, FactionBalanceRow, PairBalanceRow,
};

#[cfg(test)]
mod tests {
    use super::*;
    use fcg_core::card::{CardDatabase, Faction};
    use fcg_core::deck::{build_starter_deck, validate_deck};
    use fcg_core::rng::GameRng;
    use fcg_core::state::{Action, GameState, Phase, PlayerId, TargetChoice};

    fn load_db() -> CardDatabase {
        let json = include_str!("../../../data/cards.json");
        CardDatabase::from_json(json).expect("data/cards.json must load cleanly")
    }

    #[test]
    fn constructed_decks_are_valid_for_all_factions_and_pairs() {
        let db = load_db();
        for f in Faction::FIVE {
            let d = build_constructed_deck(&db, &[f]);
            assert!(validate_deck(&db, &d).is_ok(), "Mono {:?} invalid", f);
        }
        for i in 0..5 {
            for j in (i + 1)..5 {
                let d = build_constructed_deck(&db, &[Faction::FIVE[i], Faction::FIVE[j]]);
                assert!(
                    validate_deck(&db, &d).is_ok(),
                    "Pair {:?}/{:?} invalid",
                    Faction::FIVE[i],
                    Faction::FIVE[j]
                );
            }
        }
    }

    #[test]
    fn campaign_decks_are_valid_for_all_chapters_and_bosses() {
        let db = load_db();
        for ch in 0..=5 {
            let regular = build_campaign_opponent_deck(&db, ch, false);
            assert!(
                validate_deck(&db, &regular).is_ok(),
                "Chapter {} regular deck invalid",
                ch
            );
            if ch >= 1 {
                let boss = build_campaign_opponent_deck(&db, ch, true);
                assert!(
                    validate_deck(&db, &boss).is_ok(),
                    "Chapter {} boss deck invalid",
                    ch
                );
            }
        }
    }

    #[test]
    fn determinize_preserves_counts_without_peeking() {
        let db = load_db();
        let d0 = build_starter_deck(&db, Faction::Ember);
        let d1 = build_starter_deck(&db, Faction::Frost);
        let state = GameState::new(&db, d0, d1, 55).unwrap();
        let mut rng = GameRng::new(99);
        let det = determinize(&state, PlayerId::P0, &mut rng);

        assert_eq!(det.players[0].hand, state.players[0].hand);
        assert_eq!(det.players[1].hand.len(), state.players[1].hand.len());
        assert_eq!(det.players[1].deck.len(), state.players[1].deck.len());
    }

    #[test]
    fn ai_uses_available_basic_lands_and_develops_an_empty_board() {
        let db = load_db();
        for cfg in [
            MctsConfig::for_difficulty(Difficulty::Easy),
            MctsConfig::deterministic(Difficulty::Normal, 25, 6),
            MctsConfig::deterministic(Difficulty::Hard, 60, 8),
        ] {
            let mut rng = GameRng::new(4);
            let mut state = GameState::new(
                &db,
                build_starter_deck(&db, Faction::Frost),
                build_starter_deck(&db, Faction::Ember),
                rng.next_u64(),
            )
            .unwrap();
            while state.active_player == PlayerId::P0 {
                state.apply_action(&db, Action::PassPriority).unwrap();
            }
            // On this seed Normal used to pass both builds despite holding
            // three Sand Dunes. No other card is playable without a land.
            assert!(matches!(
                choose_action(&db, &state, cfg, &mut rng),
                Action::PlayLand { .. }
            ));
            // Even on a later turn with no army, don't end the turn
            // instead of summoning a playable soldier.
            state.phase = Phase::SecondBuild;
            state.player_mut(PlayerId::P1).hand = vec!["0001".into()];
            state.player_mut(PlayerId::P1).essence.ember = 2;
            let soldier = choose_action(&db, &state, cfg, &mut rng);
            assert!(matches!(soldier, Action::PlaySoldier { .. }));
            state.apply_action(&db, soldier).unwrap();
            assert_eq!(
                choose_action(&db, &state, cfg, &mut rng),
                Action::PassPriority
            );
        }
    }

    #[test]
    fn easy_attacks_an_open_board_before_and_at_lethal() {
        let db = load_db();
        let deck = build_starter_deck(&db, Faction::Ember);
        let mut state = GameState::new(&db, deck.clone(), deck, 17).unwrap();
        let actor = state.active_player;
        state.player_mut(actor).hand = vec!["0001".into()];
        state.player_mut(actor).essence.ember = 2;
        state
            .apply_action(
                &db,
                Action::PlaySoldier {
                    hand_index: 0,
                    target: TargetChoice::None,
                },
            )
            .unwrap();
        state.permanents[0].summoning_sick = false;
        state.apply_action(&db, Action::PassPriority).unwrap();
        assert_eq!(state.phase, Phase::BattleDeclareAttackers);
        for life in [20, 3] {
            state.player_mut(actor.opponent()).life = life;
            let action = choose_heuristic_action(&db, &state);
            assert_eq!(
                action,
                Action::DeclareAttackers {
                    attackers: vec![state.permanents[0].id]
                }
            );
            state.clone().apply_action(&db, action).unwrap();
        }
    }

    #[test]
    fn free_gear_does_not_keep_the_ai_in_build_forever() {
        let db = load_db();
        let deck = build_starter_deck(&db, Faction::Ember);
        let mut state = GameState::new(&db, deck.clone(), deck, 17).unwrap();
        let actor = state.priority_player;
        state.player_mut(actor).hand = vec!["0001".into(), "0001".into(), "0058".into()];
        state.player_mut(actor).essence.ember = 7;
        for _ in 0..2 {
            state
                .apply_action(
                    &db,
                    Action::PlaySoldier {
                        hand_index: 0,
                        target: TargetChoice::None,
                    },
                )
                .unwrap();
        }
        state
            .apply_action(
                &db,
                Action::PlayRelic {
                    hand_index: 0,
                    target: TargetChoice::None,
                },
            )
            .unwrap();

        let mut rng = GameRng::new(22);
        for _ in 0..8 {
            let action = choose_action(
                &db,
                &state,
                MctsConfig::for_difficulty(Difficulty::Easy),
                &mut rng,
            );
            state.apply_action(&db, action).unwrap();
            if state.phase != Phase::FirstBuild {
                break;
            }
        }
        assert_ne!(state.phase, Phase::FirstBuild, "{:?}", state.log);
    }

    #[test]
    fn mcts_hard_beats_easy_heuristic_in_mirror_benchmark() {
        let db = load_db();
        let hard = MctsConfig::deterministic(Difficulty::Hard, 32, 8);
        let easy = MctsConfig::for_difficulty(Difficulty::Easy);
        let report = run_mcts_vs_heuristic_benchmark(&db, 6, hard, easy, 1000);
        assert!(
            report.mcts_win_rate >= 0.5,
            "Expected MCTS to match or outperform heuristic (got {:.1}%: {}-{}-{})",
            report.mcts_win_rate * 100.0,
            report.mcts_wins,
            report.heuristic_wins,
            report.draws
        );
    }
}
