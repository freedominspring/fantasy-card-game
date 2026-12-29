//! Progression, 10-year supply economy, campaign/XP, and atomic trading.

pub mod booster;
pub mod campaign;
pub mod collection;
pub mod starter;
pub mod trade;

#[cfg(test)]
mod tests {
    use crate::booster::*;
    use crate::campaign::*;
    use crate::collection::*;
    use crate::starter::*;
    use crate::trade::*;
    use fcg_core::card::CardDatabase;
    use fcg_core::rng::GameRng;

    fn load_db() -> CardDatabase {
        let json = include_str!("../../../data/cards.json");
        CardDatabase::from_json(json).expect("data/cards.json must load cleanly")
    }

    #[test]
    fn ten_year_supply_simulation_matches_spec() {
        let db = load_db();
        let report = simulate_set_exhaustion(&db, 1.0, 2026);
        assert_eq!(report.total_non_basic_supply, 102_944);
        assert!(
            (9.8..=10.2).contains(&report.years_to_exhaustion),
            "Expected ~10.0 years at 1 hr/day, got {:.2} years ({} play boosters)",
            report.years_to_exhaustion,
            report.play_boosters_needed
        );
    }

    #[test]
    fn active_play_timer_awards_packs_and_enforces_anti_idle_and_early_concede() {
        let mut timer = ActivePlayTimer::default();
        // 30 minutes of active play (with periodic actions) -> 1 booster
        for _ in 0..30 {
            timer.record_action();
            timer.tick_active(60);
        }
        assert_eq!(timer.finish_match(6, false), 1);
        assert_eq!(timer.pending_boosters, 1);

        // Conceding before round 3 forfeits that match's timer credit
        timer.record_action();
        timer.tick_active(100);
        assert_eq!(timer.finish_match(2, true), 0);
        assert_eq!(timer.accumulated_secs, 0);

        // Anti-idle prompt at 90s and pause at 120s
        timer.record_action();
        timer.tick_active(95);
        assert!(timer.needs_idle_prompt());
        timer.tick_active(200); // Only 25s more credited up to 120s cap
        assert_eq!(timer.current_match_secs, 120);
    }

    #[test]
    fn pity_timer_guarantees_crown_on_20th_pack() {
        let db = load_db();
        let mut col = DeviceCollection::new("pity-test");
        let mut pity = PityState {
            packs_without_renowned_plus: 2,
            packs_without_crown: 19,
        };
        let mut rng = GameRng::new(7);
        let outcome = open_booster(&db, &mut col, &mut pity, "base-01", &mut rng);
        match outcome {
            BoosterOutcome::Opened { cards } => {
                assert_eq!(cards.len(), 14);
                assert!(
                    cards.iter().any(
                        |c| db.get(&c.card_id).unwrap().rarity == fcg_core::card::Rarity::Crown
                    ),
                    "20th pack after 19 non-Crown packs must guarantee a Crown"
                );
                assert_eq!(pity.packs_without_crown, 0);
            }
            _ => panic!("Expected opened pack"),
        }
    }

    #[test]
    fn campaign_unlocks_and_level_curve_work() {
        let mut p = PlayerProgress::default();
        assert!(p.is_chapter_unlocked(0));
        assert!(!p.is_chapter_unlocked(1));

        // Finish all 4 prologue battles -> unlocks Chapter 1
        for b in 0..4 {
            p.record_campaign_win(0, b, false);
        }
        assert!(p.is_chapter_unlocked(1));
        assert!(p.level >= 2);

        // Boss defeat grants bonus booster + Renowned card
        p.record_campaign_win(1, 0, true);
        assert_eq!(p.bonus_renowned_earned, 1);

        // Push past level 30 -> earns cosmetic shards
        p.add_xp(40_000);
        assert_eq!(p.level, 30);
        assert!(p.cosmetic_shards > 0);
    }

    #[test]
    fn atomic_trade_preserves_mint_caps_rejects_duplicates_and_chains_hashes() {
        let db = load_db();
        let mut col_a = DeviceCollection::new("phone-a");
        let mut col_b = DeviceCollection::new("phone-b");
        let mut ledger_a = TradeLedger::default();
        let mut ledger_b = TradeLedger::default();

        let c_a = col_a.mint_card(&db, "base-01", "0001").unwrap();
        let c_b = col_b.mint_card(&db, "base-01", "0002").unwrap();

        let mut session = TradeSession::new("trade-001");
        session.set_offer_a(vec![c_a.serial.clone()]).unwrap();
        session.set_offer_b(vec![c_b.serial.clone()]).unwrap();

        // Must lock before confirming
        assert_eq!(session.confirm(true), Err(TradeError::NotLocked));
        session.lock(true);
        session.lock(false);
        session.confirm(true).unwrap();
        // Editing resets locks & confirmations!
        session.set_offer_a(vec![c_a.serial.clone()]).unwrap();
        assert!(!session.locked_a && !session.confirmed_a);

        session.lock(true);
        session.lock(false);
        session.confirm(true).unwrap();
        session.confirm(false).unwrap();

        session
            .commit_atomic(
                &db,
                &mut col_a,
                &mut col_b,
                &mut ledger_a,
                &mut ledger_b,
                1735430000,
            )
            .unwrap();

        // Ownership swapped, mint counts NEVER refunded or consumed by trade!
        assert_eq!(col_a.owned_count("0001"), 0);
        assert_eq!(col_a.owned_count("0002"), 1);
        assert_eq!(col_a.minted_count("base-01", "0001"), 1);
        assert_eq!(col_a.minted_count("base-01", "0002"), 0);

        // Hash-chained ledger verifies cleanly and detects tampering
        assert!(ledger_a.verify_chain());
        assert!(ledger_b.verify_chain());
        ledger_a.entries[0].party_a = "tampered".into();
        assert!(!ledger_a.verify_chain());

        // Duplicate serial rejection
        let dup = col_a.owned[0].clone();
        assert!(matches!(
            col_a.receive_from_trade(&db, dup),
            Err(CollectionError::DuplicateSerial(_))
        ));
    }

    #[test]
    fn ten_thousand_random_starter_decks_are_legal_castable_and_in_power_band() {
        let db = load_db();
        let mut min_p = f64::INFINITY;
        let mut max_p = f64::NEG_INFINITY;

        for seed in 0u64..10_000 {
            let mut col = DeviceCollection::new("fresh-install");
            let gen = generate_starter_deck(&db, &mut col, "base-01", seed)
                .expect("Starter deck generation must succeed on every fresh install");

            assert_eq!(gen.card_ids.len(), 40);
            assert!(
                fcg_core::deck::validate_deck(&db, &gen.card_ids).is_ok(),
                "Seed {} failed deck validation",
                seed
            );
            assert!(gen.soldier_count >= 15, "Seed {} had < 15 soldiers", seed);
            assert!(
                gen.interaction_count >= 2,
                "Seed {} had < 2 interaction spells",
                seed
            );
            assert!(
                (STARTER_POWER_MIN..=STARTER_POWER_MAX).contains(&gen.power_score),
                "Seed {} power {:.2} outside [{:.1}, {:.1}]",
                seed,
                gen.power_score,
                STARTER_POWER_MIN,
                STARTER_POWER_MAX
            );
            min_p = min_p.min(gen.power_score);
            max_p = max_p.max(gen.power_score);

            // Check no Crown cards & every non-basic card is castable with the deck's Basic Lands
            let mut basic_count = 0usize;
            for cid in &gen.card_ids {
                let c = db.get(cid).unwrap();
                assert_ne!(c.rarity, fcg_core::card::Rarity::Crown);
                if c.is_basic_land() {
                    basic_count += 1;
                } else {
                    assert!(
                        is_castable_in_factions(c, &gen.factions),
                        "Seed {} card {} uncastable in {:?}",
                        seed,
                        c.name,
                        gen.factions
                    );
                }
            }
            assert_eq!(basic_count, 17);
            assert_eq!(gen.minted_instances.len(), 23);
        }
        assert!(min_p >= STARTER_POWER_MIN && max_p <= STARTER_POWER_MAX);
    }
}
