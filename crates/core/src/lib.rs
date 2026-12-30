//! Pure game rules engine with zero I/O.
//!
//! `fcg-core` is the single authority for card loading, deck validation,
//! turn phases, Essence/mana, combat keywords, stack/response windows,
//! and data-driven card abilities.

pub mod ability;
pub mod card;
pub mod deck;
pub mod engine;
pub mod rng;
pub mod rules_parser;
pub mod state;
pub mod stats;
pub mod ux;

#[cfg(test)]
mod tests {
    use crate::ability::EntersTappedRule;
    use crate::card::{CardDatabase, CardType, Faction, Keyword};
    use crate::deck::{build_starter_deck, validate_deck, DeckError};
    use crate::state::*;

    fn load_db() -> CardDatabase {
        let json = include_str!("../../../data/cards.json");
        CardDatabase::from_json(json).expect("data/cards.json must compile cleanly")
    }

    fn setup_clean_game(db: &CardDatabase) -> GameState {
        let d0 = build_starter_deck(db, Faction::Ember);
        let d1 = build_starter_deck(db, Faction::Verdant);
        let mut g = GameState::new(db, d0, d1, 42).unwrap();
        // Force P0 as active player with clean hands for deterministic scenario tests
        g.active_player = PlayerId::P0;
        g.priority_player = PlayerId::P0;
        g.phase = Phase::FirstBuild;
        g.players[0].hand.clear();
        g.players[1].hand.clear();
        g
    }

    fn put_permanent(
        g: &mut GameState,
        db: &CardDatabase,
        owner: PlayerId,
        name: &str,
        sick: bool,
    ) -> PermanentId {
        let def = db
            .get_by_name(name)
            .unwrap_or_else(|| panic!("Card '{name}' not found"));
        let id = g.next_permanent_id;
        g.next_permanent_id += 1;
        g.permanents.push(Permanent {
            id,
            card_id: def.id.clone(),
            name: def.name.clone(),
            owner,
            controller: owner,
            card_type: def.card_type,
            factions: def.factions.clone(),
            subtypes: def.subtypes.clone(),
            is_token: false,
            legendary: def.legendary,
            base_attack: def.attack.unwrap_or(0),
            base_health: def.health.unwrap_or(0),
            keywords: def.keywords.clone(),
            damage: 0,
            tapped: false,
            summoning_sick: sick,
            skip_next_ready: false,
            cant_attack_or_block_turns: 0,
            cant_block_this_turn: false,
            temp_attack: 0,
            temp_health: 0,
            temp_keywords: vec![],
            combat_damage_prevented: false,
            attached_to: None,
            set_aside_card: None,
            mend_used_this_turn: false,
            opt_trigger_used: false,
            survival_used: false,
        });
        id
    }

    #[test]
    fn all_1000_cards_compile_with_zero_ignored_text() {
        let db = load_db();
        assert_eq!(db.len(), 1000);
        for card in db.all() {
            if !card.rules_text.trim().is_empty() {
                let ab = &card.abilities;
                let has_any = ab.enters_tapped != EntersTappedRule::Ready
                    || ab.mend.is_some()
                    || !ab.static_mods.is_empty()
                    || !ab.triggers.is_empty()
                    || !ab.activated.is_empty()
                    || !ab.spell_effects.is_empty()
                    || !ab.replacements.is_empty();
                assert!(
                    has_any,
                    "Card #{} ({}) has rules_text '{}' but compiled to empty abilities",
                    card.id, card.name, card.rules_text
                );
            }
        }
    }

    #[test]
    fn deck_validation_enforces_size_and_copy_limits() {
        let db = load_db();
        let valid = build_starter_deck(&db, Faction::Dawn);
        assert!(validate_deck(&db, &valid).is_ok());

        // Wrong size
        assert_eq!(
            validate_deck(&db, &valid[..39]),
            Err(DeckError::WrongSize(39))
        );

        // Exceeds 3-copy limit for Folk card (#0001 Orc Foot Soldiers)
        let mut too_many = valid.clone();
        for slot in too_many.iter_mut().take(4) {
            *slot = "0001".to_string();
        }
        assert!(matches!(
            validate_deck(&db, &too_many),
            Err(DeckError::ExceedsCopyLimit { limit: 3, .. })
        ));

        // Exceeds 2-copy limit for Crown card (King Arthur #0018)
        let arthur = db.get_by_name("King Arthur").unwrap();
        let mut too_many_crown = valid.clone();
        for slot in too_many_crown.iter_mut().take(3) {
            *slot = arthur.id.clone();
        }
        assert!(matches!(
            validate_deck(&db, &too_many_crown),
            Err(DeckError::ExceedsCopyLimit { limit: 2, .. })
        ));
    }

    #[test]
    fn land_limit_and_essence_rules_enforced() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        let dunes = db.get_by_name("Sand Dunes").unwrap().id.clone();
        let orc = db.get_by_name("Orc Foot Soldiers").unwrap().id.clone(); // Cost 1 + E

        g.players[0].hand.push(dunes.clone());
        g.players[0].hand.push(dunes.clone());
        g.players[0].hand.push(orc.clone());

        // Cannot play Orc with 0 Lands
        assert_eq!(
            g.apply_action(
                &db,
                Action::PlaySoldier {
                    hand_index: 2,
                    target: TargetChoice::None
                }
            ),
            Err(RuleViolation::InsufficientEssence)
        );

        // Play first Land -> OK
        g.apply_action(&db, Action::PlayLand { hand_index: 0 })
            .unwrap();
        // Second Land in same turn -> rejected!
        assert_eq!(
            g.apply_action(&db, Action::PlayLand { hand_index: 0 }),
            Err(RuleViolation::LandLimitReached)
        );

        // Explicit TapForEssence works, and double-tapping is rejected
        let land_id = g.permanents[0].id;
        g.apply_action(
            &db,
            Action::TapForEssence {
                permanent_id: land_id,
                option_index: 0,
                any_choice: None,
            },
        )
        .unwrap();
        assert_eq!(g.players[0].essence.ember, 1);
        assert_eq!(
            g.apply_action(
                &db,
                Action::TapForEssence {
                    permanent_id: land_id,
                    option_index: 0,
                    any_choice: None,
                }
            ),
            Err(RuleViolation::AlreadyTapped(land_id))
        );

        // Still only 1 Essence, Orc needs 1 + E -> rejected
        assert_eq!(
            g.apply_action(
                &db,
                Action::PlaySoldier {
                    hand_index: 1,
                    target: TargetChoice::None
                }
            ),
            Err(RuleViolation::InsufficientEssence)
        );

        // Add a second Sand Dunes in play -> now Orc plays cleanly!
        put_permanent(&mut g, &db, PlayerId::P0, "Sand Dunes", false);
        g.apply_action(
            &db,
            Action::PlaySoldier {
                hand_index: 1,
                target: TargetChoice::None,
            },
        )
        .unwrap();
        assert_eq!(
            g.permanents
                .iter()
                .filter(|p| p.card_type == CardType::Soldier)
                .count(),
            1
        );
    }

    #[test]
    fn tap_costs_cannot_spend_the_same_land_twice() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        let p = PlayerId::P0;
        let shrine = put_permanent(&mut g, &db, p, "Rootbound Shrine", false);
        for _ in 0..3 {
            put_permanent(&mut g, &db, p, "Forest", false);
        }
        let activate = Action::ActivateAbility {
            permanent_id: shrine,
            ability_index: 1,
            target: TargetChoice::None,
        };
        assert_eq!(
            g.apply_action(&db, activate.clone()),
            Err(RuleViolation::InsufficientEssence)
        );
        assert!(!g.legal_actions(&db).contains(&activate));
        assert!(g.permanents.iter().all(|p| !p.tapped));
        put_permanent(&mut g, &db, p, "Forest", false);
        g.apply_action(&db, activate).unwrap();
        assert_eq!(g.permanents.iter().filter(|p| p.tapped).count(), 5);
        assert_eq!(g.permanents.iter().filter(|p| p.is_token).count(), 1);
    }

    #[test]
    fn auto_tap_does_not_kill_a_player_with_enough_safe_lands() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        let p = PlayerId::P0;
        g.player_mut(p).life = 1;
        let painful = put_permanent(&mut g, &db, p, "Bronze Foundry", false);
        for _ in 0..2 {
            put_permanent(&mut g, &db, p, "Sand Dunes", false);
        }
        g.player_mut(p).hand.push("0001".into()); // Orc Foot Soldiers, 1 + E
        g.apply_action(
            &db,
            Action::PlaySoldier {
                hand_index: 0,
                target: TargetChoice::None,
            },
        )
        .unwrap();
        assert_eq!(g.result, None);
        assert_eq!(g.player(p).life, 1);
        assert!(!g.permanent(painful).unwrap().tapped);
    }

    #[test]
    fn auto_tap_keeps_flexible_sources_for_the_pips_that_need_them() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        let p = PlayerId::P0;
        put_permanent(&mut g, &db, p, "Frozen Marsh", false);
        for _ in 0..5 {
            put_permanent(&mut g, &db, p, "Forest", false);
        }
        g.player_mut(p).hand.push("0967".into()); // Moss Bowman, 4 + V + F
        assert_eq!(g.playable_hand_indices(&db, p), vec![0]);
        g.apply_action(
            &db,
            Action::PlaySoldier {
                hand_index: 0,
                target: TargetChoice::None,
            },
        )
        .unwrap();
        assert_eq!(g.permanents.iter().filter(|p| p.tapped).count(), 6);
        assert_eq!(g.player(p).essence.total(false), 0);
    }

    #[test]
    fn auto_tap_can_reserve_double_spell_essence_for_generic_costs() {
        let db = load_db();
        for land in ["Sand Dunes", "Bronze Foundry"] {
            let mut g = setup_clean_game(&db);
            let p = PlayerId::P0;
            put_permanent(&mut g, &db, p, "Orb of Power", false);
            put_permanent(&mut g, &db, p, land, false);
            g.player_mut(p).hand.push("0055".into()); // Goblin Horde, 2 + E
            g.apply_action(
                &db,
                Action::CastSpell {
                    hand_index: 0,
                    chosen_x: 0,
                    mode: 0,
                    target: TargetChoice::None,
                },
            )
            .unwrap();
            assert_eq!(g.permanents.iter().filter(|p| p.is_token).count(), 3);
            assert_eq!(g.player(p).essence.total(true), 0);
        }
    }

    #[test]
    fn summoning_sickness_vs_rush_and_bulwark() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        let sick_orc = put_permanent(&mut g, &db, PlayerId::P0, "Orc Foot Soldiers", true);
        // Find a Rush soldier and a Bulwark soldier from the 1,000-card DB
        let rush_card = db
            .all()
            .iter()
            .find(|c| c.card_type == CardType::Soldier && c.has_keyword(Keyword::Rush))
            .unwrap();
        let bulwark_card = db
            .all()
            .iter()
            .find(|c| c.card_type == CardType::Soldier && c.has_keyword(Keyword::Bulwark))
            .unwrap();
        let rush_id = put_permanent(&mut g, &db, PlayerId::P0, &rush_card.name, true);
        let bulwark_id = put_permanent(&mut g, &db, PlayerId::P0, &bulwark_card.name, false);

        g.phase = Phase::BattleDeclareAttackers;

        // Summoning-sick non-Rush soldier cannot attack
        assert_eq!(
            g.apply_action(
                &db,
                Action::DeclareAttackers {
                    attackers: vec![sick_orc]
                }
            ),
            Err(RuleViolation::SummoningSickness(sick_orc))
        );

        // Rush soldier CAN attack on turn 1, and Bulwark soldier does NOT tap when attacking!
        g.apply_action(
            &db,
            Action::DeclareAttackers {
                attackers: vec![rush_id, bulwark_id],
            },
        )
        .unwrap();
        assert!(g.permanent(rush_id).unwrap().tapped);
        assert!(!g.permanent(bulwark_id).unwrap().tapped);
    }

    #[test]
    fn evasion_keywords_skyborne_lookout_nightveil_nimble() {
        let db = load_db();
        let mut g = setup_clean_game(&db);

        let sky_card = db
            .all()
            .iter()
            .find(|c| c.card_type == CardType::Soldier && c.has_keyword(Keyword::Skyborne))
            .unwrap();
        let look_card = db
            .all()
            .iter()
            .find(|c| c.card_type == CardType::Soldier && c.has_keyword(Keyword::Lookout))
            .unwrap();
        let veil_card = db
            .all()
            .iter()
            .find(|c| c.card_type == CardType::Soldier && c.has_keyword(Keyword::Nightveil))
            .unwrap();
        let nimble_card = db
            .all()
            .iter()
            .find(|c| c.card_type == CardType::Soldier && c.has_keyword(Keyword::Nimble))
            .unwrap();

        let sky_a = put_permanent(&mut g, &db, PlayerId::P0, &sky_card.name, false);
        let veil_a = put_permanent(&mut g, &db, PlayerId::P0, &veil_card.name, false);
        let nimble_a = put_permanent(&mut g, &db, PlayerId::P0, &nimble_card.name, false);

        // P1 defenders: Orc Foot Soldiers (3/2 Ember, no keywords) and a Lookout soldier
        let orc_b = put_permanent(&mut g, &db, PlayerId::P1, "Orc Foot Soldiers", false);
        let look_b = put_permanent(&mut g, &db, PlayerId::P1, &look_card.name, false);
        let shadow_b = put_permanent(&mut g, &db, PlayerId::P1, "Zombie", false); // 2/2 Shadow

        // Skyborne cannot be blocked by Orc, CAN be blocked by Lookout
        assert!(g.validate_block_pair(&db, orc_b, sky_a).is_err());
        assert!(g.validate_block_pair(&db, look_b, sky_a).is_ok());

        // Nightveil cannot be blocked by Ember Orc, CAN be blocked by Shadow Zombie
        assert!(g.validate_block_pair(&db, orc_b, veil_a).is_err());
        assert!(g.validate_block_pair(&db, shadow_b, veil_a).is_ok());

        // Nimble cannot be blocked by 3-attack Orc, CAN be blocked by 2-attack Zombie
        assert!(g.validate_block_pair(&db, orc_b, nimble_a).is_err());
        assert!(g.validate_block_pair(&db, shadow_b, nimble_a).is_ok());
    }

    #[test]
    fn vanguard_kills_before_step2_and_overwhelm_siphon_work() {
        let db = load_db();
        let mut g = setup_clean_game(&db);

        // Put a Vanguard 3/2 attacker vs a 3/2 non-Vanguard defender -> Vanguard survives!
        let van_id = put_permanent(&mut g, &db, PlayerId::P0, "Orc Foot Soldiers", false);
        g.permanent_mut(van_id)
            .unwrap()
            .keywords
            .push(Keyword::Vanguard);
        g.permanent_mut(van_id)
            .unwrap()
            .keywords
            .push(Keyword::Siphon);

        let def_id = put_permanent(&mut g, &db, PlayerId::P1, "Orc Foot Soldiers", false);

        g.phase = Phase::BattleDeclareAttackers;
        g.apply_action(
            &db,
            Action::DeclareAttackers {
                attackers: vec![van_id],
            },
        )
        .unwrap();
        g.apply_action(
            &db,
            Action::DeclareBlockers {
                assignments: vec![(def_id, van_id)],
            },
        )
        .unwrap();

        // Defender died in Step 1, so Vanguard took 0 damage and Siphon healed P0 by 3!
        assert!(g.permanent(def_id).is_none());
        assert!(g.permanent(van_id).is_some());
        assert_eq!(g.permanent(van_id).unwrap().damage, 0);
        assert_eq!(g.players[0].life, 23);

        // Overwhelm test: 5/5 Overwhelm blocked by 2/2 -> defender dies and P1 takes 3 excess damage!
        let ov_id = put_permanent(&mut g, &db, PlayerId::P0, "Dragon", false);
        g.permanent_mut(ov_id).unwrap().base_attack = 5;
        g.permanent_mut(ov_id).unwrap().keywords = vec![Keyword::Overwhelm];
        let small_b = put_permanent(&mut g, &db, PlayerId::P1, "Zombie", false);
        let (_, zhp) = g.effective_stats(&db, small_b);
        g.phase = Phase::BattleDeclareAttackers;
        g.priority_player = PlayerId::P0;
        g.apply_action(
            &db,
            Action::DeclareAttackers {
                attackers: vec![ov_id],
            },
        )
        .unwrap();
        g.apply_action(
            &db,
            Action::DeclareBlockers {
                assignments: vec![(small_b, ov_id)],
            },
        )
        .unwrap();
        assert!(g.permanent(small_b).is_none());
        assert_eq!(g.players[1].life, 20 - (5 - zhp));
    }

    #[test]
    fn twinblow_strikes_twice_and_twilight_survives_first_destruction() {
        let db = load_db();
        let mut g = setup_clean_game(&db);

        let twin_card = db
            .all()
            .iter()
            .find(|c| c.has_keyword(Keyword::Twinblow))
            .unwrap();
        let twin_id = put_permanent(&mut g, &db, PlayerId::P0, &twin_card.name, false);
        let (atk, _) = g.effective_stats(&db, twin_id);
        g.phase = Phase::BattleDeclareAttackers;
        g.apply_action(
            &db,
            Action::DeclareAttackers {
                attackers: vec![twin_id],
            },
        )
        .unwrap();
        g.apply_action(&db, Action::PassPriority).unwrap(); // No blockers
        assert_eq!(g.players[1].life, 20 - atk * 2);

        // Twilight the Black Cat survives first lethal damage
        let twi = put_permanent(&mut g, &db, PlayerId::P1, "Twilight the Black Cat", false);
        let orc = put_permanent(&mut g, &db, PlayerId::P0, "Orc Foot Soldiers", false); // 3/2
        g.phase = Phase::BattleDeclareAttackers;
        g.priority_player = PlayerId::P0;
        g.apply_action(
            &db,
            Action::DeclareAttackers {
                attackers: vec![orc],
            },
        )
        .unwrap();
        g.apply_action(
            &db,
            Action::DeclareBlockers {
                assignments: vec![(twi, orc)],
            },
        )
        .unwrap();
        let twi_after = g
            .permanent(twi)
            .expect("Twilight must survive first destruction");
        assert!(twi_after.survival_used);
        assert!(twi_after.tapped);
        assert_eq!(twi_after.damage, 0);
    }

    #[test]
    fn legend_uniqueness_and_equip_max_two_gear_enforced() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        for _ in 0..8 {
            put_permanent(&mut g, &db, PlayerId::P0, "Green Plains", false);
        }
        let arthur = db.get_by_name("King Arthur").unwrap();
        put_permanent(&mut g, &db, PlayerId::P0, "King Arthur", false);
        g.players[0].hand.push(arthur.id.clone());

        assert_eq!(
            g.apply_action(
                &db,
                Action::PlaySoldier {
                    hand_index: 0,
                    target: TargetChoice::None
                }
            ),
            Err(RuleViolation::DuplicateLegend("King Arthur".into()))
        );

        // Equip up to 2 Gear, 3rd Gear rejected!
        let soldier = put_permanent(&mut g, &db, PlayerId::P0, "Orc Foot Soldiers", false);
        let gear_cards: Vec<_> = db.all().iter().filter(|c| c.is_gear()).take(3).collect();
        let g1 = put_permanent(&mut g, &db, PlayerId::P0, &gear_cards[0].name, false);
        let g2 = put_permanent(&mut g, &db, PlayerId::P0, &gear_cards[1].name, false);
        let g3 = put_permanent(&mut g, &db, PlayerId::P0, &gear_cards[2].name, false);

        g.apply_action(
            &db,
            Action::EquipGear {
                gear_id: g1,
                soldier_id: soldier,
            },
        )
        .unwrap();
        g.apply_action(
            &db,
            Action::EquipGear {
                gear_id: g2,
                soldier_id: soldier,
            },
        )
        .unwrap();
        assert_eq!(
            g.apply_action(
                &db,
                Action::EquipGear {
                    gear_id: g3,
                    soldier_id: soldier
                }
            ),
            Err(RuleViolation::IllegalEquip(g3))
        );
    }

    #[test]
    fn timing_deed_vs_reply_and_lifo_stack() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        for _ in 0..4 {
            put_permanent(&mut g, &db, PlayerId::P0, "Green Plains", false);
            put_permanent(&mut g, &db, PlayerId::P1, "Shadow Lands", false);
        }
        let deed = db.get_by_name("War March").unwrap(); // Deed
        let reply = db.get_by_name("Dark Night").unwrap(); // Reply (1 + S)
        let war_cry = db.get_by_name("War Cry").unwrap(); // Reply (1 + E)
        put_permanent(&mut g, &db, PlayerId::P0, "Sand Dunes", false);

        g.players[0].hand.push(deed.id.clone());
        g.players[0].hand.push(war_cry.id.clone());
        g.players[1].hand.push(reply.id.clone());

        // P0 casts War Cry (Reply); P1 has Dark Night (Reply) so P1 gets priority!
        g.apply_action(
            &db,
            Action::CastSpell {
                hand_index: 1,
                chosen_x: 0,
                mode: 0,
                target: TargetChoice::None,
            },
        )
        .unwrap();
        assert_eq!(g.priority_player, PlayerId::P1);
        assert_eq!(g.stack.len(), 1);

        // P1 cannot cast a Deed during P0's turn/response window
        g.players[1].hand.push(deed.id.clone());
        assert!(matches!(
            g.apply_action(
                &db,
                Action::CastSpell {
                    hand_index: 1,
                    chosen_x: 0,
                    mode: 0,
                    target: TargetChoice::None,
                }
            ),
            Err(RuleViolation::IllegalTiming(_))
        ));

        // P1 responds with Dark Night (Reply) -> LIFO resolves Dark Night first (sets Night)!
        g.apply_action(
            &db,
            Action::CastSpell {
                hand_index: 0,
                chosen_x: 0,
                mode: 0,
                target: TargetChoice::None,
            },
        )
        .unwrap();
        assert_eq!(g.time_of_day, TimeOfDay::Night);
    }

    #[test]
    fn day_night_werewolf_and_mend_and_round15_fatigue() {
        let db = load_db();
        let mut g = setup_clean_game(&db);

        // Werewolf gets +2/+2 during Night
        let ww = put_permanent(&mut g, &db, PlayerId::P0, "Werewolf", false);
        let (day_a, day_h) = g.effective_stats(&db, ww);
        g.time_of_day = TimeOfDay::Night;
        let (night_a, night_h) = g.effective_stats(&db, ww);
        assert_eq!((night_a, night_h), (day_a + 2, day_h + 2));

        // Mend N removes damage
        for _ in 0..3 {
            put_permanent(&mut g, &db, PlayerId::P0, "Lands of Ice", false);
        }
        let troll = put_permanent(&mut g, &db, PlayerId::P0, "Troll", false);
        g.permanent_mut(troll).unwrap().damage = 2;
        g.apply_action(
            &db,
            Action::ActivateMend {
                permanent_id: troll,
            },
        )
        .unwrap();
        assert_eq!(g.permanent(troll).unwrap().damage, 0);
        // Second Mend in same turn is rejected
        g.permanent_mut(troll).unwrap().damage = 1;
        assert_eq!(
            g.apply_action(
                &db,
                Action::ActivateMend {
                    permanent_id: troll
                }
            ),
            Err(RuleViolation::IllegalMend)
        );

        // Round 15 fatigue deals 1 life loss at Close
        g.round = 15;
        g.phase = Phase::SecondBuild;
        let life_before = g.players[0].life;
        g.apply_action(&db, Action::PassPriority).unwrap();
        assert_eq!(g.players[0].life, life_before - 1);
    }

    #[test]
    fn duelist_empty_deck_draw_and_deterministic_replay() {
        let db = load_db();
        let mut g = setup_clean_game(&db);

        // Duelist gets +1/+1 when blocking or becoming blocked
        let duelist_card = db
            .all()
            .iter()
            .find(|c| c.has_keyword(Keyword::Duelist))
            .unwrap();
        let d_id = put_permanent(&mut g, &db, PlayerId::P0, &duelist_card.name, false);
        let (da, dh) = g.effective_stats(&db, d_id);
        let blk = put_permanent(&mut g, &db, PlayerId::P1, "Halfling Foot Soldiers", false);
        g.phase = Phase::BattleDeclareAttackers;
        g.apply_action(
            &db,
            Action::DeclareAttackers {
                attackers: vec![d_id],
            },
        )
        .unwrap();
        g.apply_action(
            &db,
            Action::DeclareBlockers {
                assignments: vec![(blk, d_id)],
            },
        )
        .unwrap();
        if let Some(surv) = g.permanent(d_id) {
            assert_eq!(surv.temp_attack, 1);
            assert_eq!(surv.temp_health, 1);
            assert_eq!(g.effective_stats(&db, d_id), (da + 1, dh + 1));
        }

        // Empty-deck loss on Draw phase
        let mut g2 = setup_clean_game(&db);
        g2.players[1].deck.clear();
        g2.phase = Phase::SecondBuild;
        g2.apply_action(&db, Action::PassPriority).unwrap();
        assert_eq!(g2.result, Some(GameResult::Winner(PlayerId::P0)));

        // Simultaneous 0 life is a Draw (Earthquake)
        let mut g3 = setup_clean_game(&db);
        g3.players[0].life = 2;
        g3.players[1].life = 2;
        for _ in 0..5 {
            put_permanent(&mut g3, &db, PlayerId::P0, "Sand Dunes", false);
        }
        let eq = db.get_by_name("Earthquake").unwrap();
        g3.players[0].hand.push(eq.id.clone());
        g3.apply_action(
            &db,
            Action::CastSpell {
                hand_index: 0,
                chosen_x: 2,
                mode: 0,
                target: TargetChoice::None,
            },
        )
        .unwrap();
        assert_eq!(g3.result, Some(GameResult::Draw));

        // Deterministic seeded replay: identical seed + actions produce identical JSON state
        let d0 = build_starter_deck(&db, Faction::Ember);
        let d1 = build_starter_deck(&db, Faction::Frost);
        let mut a = GameState::new(&db, d0.clone(), d1.clone(), 999).unwrap();
        let mut b = GameState::new(&db, d0, d1, 999).unwrap();
        for _ in 0..10 {
            if a.is_over() {
                break;
            }
            let act = a.legal_actions(&db).into_iter().last().unwrap();
            a.apply_action(&db, act.clone()).unwrap();
            b.apply_action(&db, act).unwrap();
        }
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            serde_json::to_string(&b).unwrap()
        );
    }

    #[test]
    fn bulk_combat_replays_once_and_records_real_stats_after_draining_events() {
        use crate::stats::{MatchStats, ProgressionSnapshot};
        use crate::ux::GameEvent;

        let db = load_db();
        let mut g = setup_clean_game(&db);
        put_permanent(&mut g, &db, PlayerId::P0, "Vampire", false);
        let mut replay = g.clone();
        for action in [
            Action::PassPriority,
            Action::AttackWithAll,
            Action::NoBlocks,
            Action::PassPriority,
            Action::Concede,
        ] {
            g.apply_action(&db, action).unwrap();
        }
        assert_eq!(g.log.len(), 5);
        for entry in &g.log {
            replay.apply_action(&db, entry.action.clone()).unwrap();
        }
        assert_eq!(g, replay);

        let events = g.drain_events();
        assert!(matches!(
            events.last(),
            Some(GameEvent::MatchEnded {
                winner: Some(PlayerId::P0)
            })
        ));
        assert!(events.contains(&GameEvent::DamageDealt {
            target_player: Some(PlayerId::P1),
            target_permanent: None,
            amount: 3,
            is_combat: true,
        }));
        let stats = MatchStats::compute(&db, &g, PlayerId::P0, 15, ProgressionSnapshot::default());
        assert_eq!(stats.life_graph.len(), 3);
        assert_eq!(
            (stats.life_graph[1].my_life, stats.life_graph[1].opp_life),
            (23, 17)
        );
        assert_eq!(stats.damage_dealt, 3);
        assert_eq!(stats.largest_hit, 3);
        assert_eq!(stats.mvp_card.unwrap().name, "Vampire");
        let defender =
            MatchStats::compute(&db, &g, PlayerId::P1, 15, ProgressionSnapshot::default());
        assert_eq!(defender.damage_taken, 3);
        assert!(defender.mvp_card.is_none());
    }

    #[test]
    fn combat_only_spells_have_a_playable_timing_window() {
        let db = load_db();
        for id in ["0666", "0682", "0795", "0819"] {
            let mut game = setup_clean_game(&db);
            let attacker = put_permanent(&mut game, &db, PlayerId::P0, "Orc Foot Soldiers", false);
            let (caster, land) = if id.starts_with("06") {
                (PlayerId::P0, "Sand Dunes")
            } else {
                (PlayerId::P1, "Green Plains")
            };
            for _ in 0..3 {
                put_permanent(&mut game, &db, caster, land, false);
            }
            game.player_mut(caster).hand.push(id.into());
            game.apply_action(&db, Action::PassPriority).unwrap();
            game.apply_action(&db, Action::AttackWithAll).unwrap();
            let cast = Action::CastSpell {
                hand_index: 0,
                chosen_x: 0,
                mode: 0,
                target: TargetChoice::Permanent(attacker),
            };
            assert_eq!(game.priority_player, caster, "{id}");
            assert!(game.legal_actions(&db).contains(&cast), "{id}");
            game.apply_action(&db, cast).unwrap();
        }
    }

    #[test]
    fn combat_replies_are_playable_and_prevention_does_not_disable_blockers() {
        use crate::stats::{MatchStats, ProgressionSnapshot};

        let db = load_db();
        let mut g = setup_clean_game(&db);
        let attacker = put_permanent(&mut g, &db, PlayerId::P0, "Orc Foot Soldiers", false);
        let blocker = put_permanent(&mut g, &db, PlayerId::P1, "Halfling Foot Soldiers", false);
        put_permanent(&mut g, &db, PlayerId::P0, "Sand Dunes", false);
        put_permanent(&mut g, &db, PlayerId::P1, "Forest", false);
        g.players[0]
            .hand
            .push(db.get_by_name("War Charge").unwrap().id.clone());
        g.players[1]
            .hand
            .push(db.get_by_name("Pixie Serenade").unwrap().id.clone());
        let reply = Action::CastSpell {
            hand_index: 0,
            chosen_x: 0,
            mode: 0,
            target: TargetChoice::Permanent(attacker),
        };
        assert!(!g.legal_actions(&db).contains(&reply));
        g.apply_action(&db, Action::PassPriority).unwrap();
        g.apply_action(&db, Action::AttackWithAll).unwrap();
        for actor in [PlayerId::P0, PlayerId::P1] {
            assert_eq!(g.priority_player, actor);
            assert!(g.legal_actions(&db).contains(&reply));
            g.apply_action(&db, reply.clone()).unwrap();
        }
        while !g.stack.is_empty() {
            g.apply_action(&db, Action::PassPriority).unwrap();
        }
        assert_eq!(g.effective_stats(&db, attacker).0, 5);
        assert!(g.permanent(attacker).unwrap().combat_damage_prevented);
        g.apply_action(
            &db,
            Action::DeclareBlockers {
                assignments: vec![(blocker, attacker)],
            },
        )
        .unwrap();
        assert!(g.permanent(attacker).is_none());
        assert_eq!(g.permanent(blocker).unwrap().damage, 0);
        assert_eq!(g.players[1].life, 20);
        let stats = MatchStats::compute(&db, &g, PlayerId::P1, 12, ProgressionSnapshot::default());
        assert_eq!(
            (
                stats.soldiers_blocked,
                stats.soldiers_destroyed,
                stats.soldiers_lost
            ),
            (1, 1, 0)
        );
        assert_eq!(stats.spells_cast, 1);
        assert_eq!(stats.cards_played_by_type[&CardType::Spell], 1);
    }

    #[test]
    fn responses_after_blocking_cannot_redeclare_or_unblock_an_attacker() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        let attacker = put_permanent(&mut g, &db, PlayerId::P0, "Sword Saint", false);
        let blocker = put_permanent(&mut g, &db, PlayerId::P1, "Halfling Foot Soldiers", false);
        for _ in 0..3 {
            put_permanent(&mut g, &db, PlayerId::P0, "Green Plains", false);
        }
        g.players[0]
            .hand
            .push(db.get_by_name("Radiant Smite").unwrap().id.clone());
        g.phase = Phase::BattleDeclareAttackers;
        g.apply_action(&db, Action::AttackWithAll).unwrap();
        g.apply_action(&db, Action::PassPriority).unwrap();
        let block = Action::DeclareBlockers {
            assignments: vec![(blocker, attacker)],
        };
        g.apply_action(&db, block.clone()).unwrap();
        assert_eq!(g.priority_player, PlayerId::P0);
        let reply = Action::CastSpell {
            hand_index: 0,
            chosen_x: 0,
            mode: 0,
            target: TargetChoice::Permanent(blocker),
        };
        assert!(g.legal_actions(&db).contains(&reply));
        g.apply_action(&db, reply).unwrap();
        assert!(g.permanent(blocker).is_none());
        assert!(g.validate_action(&db, &block).is_err());
        assert!(g.validate_action(&db, &Action::NoBlocks).is_err());
        g.apply_action(&db, Action::PassPriority).unwrap();
        assert_eq!(g.phase, Phase::SecondBuild);
        assert_eq!(g.players[1].life, 20);
    }

    #[test]
    fn hits_preserve_duplicate_attackers_and_only_report_damage_after_prevention() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        let a = put_permanent(&mut g, &db, PlayerId::P0, "Vampire", false);
        let b = put_permanent(&mut g, &db, PlayerId::P0, "Vampire", false);
        g.phase = Phase::BattleDeclareAttackers;
        g.players[1].prevent_next_damage = 2;
        g.apply_action(
            &db,
            Action::DeclareAttackers {
                attackers: vec![b, a],
            },
        )
        .unwrap();
        assert!(g.player_hits.is_empty());
        g.apply_action(&db, Action::NoBlocks).unwrap();
        assert_eq!(g.players[1].life, 16);
        assert_eq!(
            g.player_hits
                .iter()
                .map(|h| (h.source, h.amount))
                .collect::<Vec<_>>(),
            vec![(b, 1), (a, 3)]
        );
        for hit in &g.player_hits {
            assert_eq!(hit.defender, PlayerId::P1);
            assert_eq!(hit.name, "Vampire");
            assert_eq!(hit.card_id, db.get_by_name("Vampire").unwrap().id);
        }
        g.apply_action(&db, Action::PassPriority).unwrap();
        assert!(g.player_hits.is_empty());
    }

    #[test]
    fn multiple_blockers_share_damage_and_first_strike_does_not_unblock_twinblow() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        let attacker = put_permanent(&mut g, &db, PlayerId::P0, "Sword Saint", false);
        g.permanent_mut(attacker).unwrap().base_attack = 5;
        let b1 = put_permanent(&mut g, &db, PlayerId::P1, "Halfling Foot Soldiers", false);
        let b2 = put_permanent(&mut g, &db, PlayerId::P1, "Orc Foot Soldiers", false);
        g.phase = Phase::BattleDeclareAttackers;
        g.apply_action(&db, Action::AttackWithAll).unwrap();
        g.apply_action(
            &db,
            Action::DeclareBlockers {
                assignments: vec![(b1, attacker), (b2, attacker)],
            },
        )
        .unwrap();
        assert!(g.permanent(b1).is_none());
        assert!(g.permanent(b2).is_none());
        assert_eq!(g.permanent(attacker).unwrap().damage, 0);
        assert!(g.player_hits.is_empty());
        assert_eq!(g.players[1].life, 20);
    }

    #[test]
    fn entering_wards_reject_wrong_targets_and_mode_highlights_cover_all_choices() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        let friendly = put_permanent(&mut g, &db, PlayerId::P0, "Orc Foot Soldiers", false);
        let enemy = put_permanent(&mut g, &db, PlayerId::P1, "Orc Foot Soldiers", false);
        for _ in 0..4 {
            put_permanent(&mut g, &db, PlayerId::P0, "Sand Dunes", false);
        }
        g.players[0]
            .hand
            .push(db.get_by_name("Dungeon Prison").unwrap().id.clone());
        let prior = g.clone();
        assert_eq!(g.playable_hand_indices(&db, PlayerId::P0), vec![0]);
        for target in [
            TargetChoice::None,
            TargetChoice::Permanent(friendly),
            TargetChoice::Permanent(999),
        ] {
            assert!(matches!(
                g.apply_action(
                    &db,
                    Action::PlayRelic {
                        hand_index: 0,
                        target
                    }
                ),
                Err(RuleViolation::IllegalTarget(_))
            ));
            assert_eq!(g, prior);
        }
        g.apply_action(
            &db,
            Action::PlayRelic {
                hand_index: 0,
                target: TargetChoice::Permanent(enemy),
            },
        )
        .unwrap();
        assert!(g.permanent(enemy).is_none());

        let mut g = setup_clean_game(&db);
        let land = put_permanent(&mut g, &db, PlayerId::P1, "Flaming Plains", false);
        for _ in 0..4 {
            put_permanent(&mut g, &db, PlayerId::P0, "Sand Dunes", false);
        }
        g.players[0]
            .hand
            .push(db.get_by_name("Fissure").unwrap().id.clone());
        assert_eq!(g.playable_hand_indices(&db, PlayerId::P0), vec![0]);
        assert!(g
            .valid_targets_for_hand_card(&db, PlayerId::P0, 0, 0)
            .is_empty());
        assert_eq!(
            g.valid_targets_for_hand_card(&db, PlayerId::P0, 0, 1),
            vec![TargetChoice::Permanent(land)]
        );
        assert!(g
            .valid_targets_for_hand_card(&db, PlayerId::P0, 0, 2)
            .is_empty());
    }

    #[test]
    fn up_to_three_targets_includes_each_subset_and_returns_only_selected_soldiers() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        for _ in 0..6 {
            put_permanent(&mut g, &db, PlayerId::P0, "Lands of Ice", false);
        }
        let friendly = put_permanent(&mut g, &db, PlayerId::P0, "War Hounds", false);
        let a = put_permanent(&mut g, &db, PlayerId::P1, "Troll", false);
        let b = put_permanent(&mut g, &db, PlayerId::P1, "Eagles", false);
        let c = put_permanent(&mut g, &db, PlayerId::P1, "War Hounds", false);
        let d = put_permanent(&mut g, &db, PlayerId::P1, "Orc Foot Soldiers", false);
        g.players[0].hand.push(
            db.get_by_name("Storm Within the Crystal")
                .unwrap()
                .id
                .clone(),
        );
        let options = g.valid_targets_for_hand_card(&db, PlayerId::P0, 0, 0);
        assert_eq!(options.len(), 1 + 4 + 6 + 4);
        assert!(options.contains(&TargetChoice::TwoPermanents(b, d)));
        let cast = |target| Action::CastSpell {
            hand_index: 0,
            chosen_x: 0,
            mode: 0,
            target,
        };
        assert!(g
            .validate_action(&db, &cast(TargetChoice::ThreePermanents(a, b, b)))
            .is_err());
        assert!(g
            .validate_action(&db, &cast(TargetChoice::ThreePermanents(a, b, friendly)))
            .is_err());
        let chosen = cast(TargetChoice::ThreePermanents(a, c, d));
        assert!(g.legal_actions(&db).contains(&chosen));
        g.apply_action(&db, chosen).unwrap();
        assert!(g.permanent(b).is_some());
        assert!(g.permanent(friendly).is_some());
        assert!(g.permanent(a).is_none() && g.permanent(c).is_none() && g.permanent(d).is_none());
        assert_eq!(g.players[1].hand.len(), 3);
        assert_eq!(g.players[0].crystals, 2);
    }

    #[test]
    fn friendly_keyword_auras_and_gear_triggers_apply_to_their_bearers() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        let attacker = put_permanent(
            &mut g,
            &db,
            PlayerId::P0,
            "Foxglove Faerie Enchanter",
            false,
        );
        assert!(!g.has_keyword(&db, attacker, Keyword::Skyborne));
        put_permanent(
            &mut g,
            &db,
            PlayerId::P0,
            "Queen of the Blossoming Court",
            true,
        );
        assert!(g.has_keyword(&db, attacker, Keyword::Skyborne));
        let blocked = put_permanent(&mut g, &db, PlayerId::P1, "Halfling Foot Soldiers", false);
        assert!(g.validate_block_pair(&db, blocked, attacker).is_err());
        let gear_id = put_permanent(&mut g, &db, PlayerId::P0, "Diamond Dawnblade", false);
        put_permanent(&mut g, &db, PlayerId::P0, "Forest", false);
        g.apply_action(
            &db,
            Action::EquipGear {
                gear_id,
                soldier_id: attacker,
            },
        )
        .unwrap();
        g.apply_action(&db, Action::PassPriority).unwrap();
        g.apply_action(&db, Action::AttackWithAll).unwrap();
        g.apply_action(&db, Action::NoBlocks).unwrap();
        assert_eq!(g.players[0].crystals, 1);
    }

    #[test]
    fn amplified_freeze_applies_to_both_selected_soldiers_for_one_ready_phase() {
        let db = load_db();
        let mut g = setup_clean_game(&db);
        for _ in 0..3 {
            put_permanent(&mut g, &db, PlayerId::P0, "Lands of Ice", false);
        }
        let a = put_permanent(&mut g, &db, PlayerId::P1, "Troll", false);
        let b = put_permanent(&mut g, &db, PlayerId::P1, "Eagles", false);
        let c = put_permanent(&mut g, &db, PlayerId::P1, "War Hounds", false);
        g.store_crystals(&db, PlayerId::P0, 1);
        g.players[0]
            .hand
            .push(db.get_by_name("Freezing Resonance").unwrap().id.clone());
        let cast = |target| Action::CastSpell {
            hand_index: 0,
            chosen_x: 0,
            mode: 0,
            target,
        };
        assert!(g
            .validate_action(&db, &cast(TargetChoice::ThreePermanents(a, b, c)))
            .is_err());
        g.apply_action(&db, cast(TargetChoice::TwoPermanents(b, c)))
            .unwrap();
        g.apply_action(&db, Action::PassPriority).unwrap();
        g.apply_action(&db, Action::PassPriority).unwrap();
        assert_eq!(g.active_player, PlayerId::P1);
        assert!(!g.permanent(a).unwrap().tapped);
        for id in [b, c] {
            let p = g.permanent(id).unwrap();
            assert!(p.tapped && !p.skip_next_ready);
        }
    }

    #[test]
    fn crystal_store_amplified_and_arena_ux_api_work() {
        use crate::ux::{PhaseStops, TurnTimerConfig, TurnTimerState, TurnTimerStatus};

        let db = load_db();
        let mut g = setup_clean_game(&db);
        let dunes = db.get_by_name("Sand Dunes").unwrap().id.clone();
        let l1 = put_permanent(&mut g, &db, PlayerId::P0, "Lands of Ice", false);
        put_permanent(&mut g, &db, PlayerId::P0, "Lands of Ice", false);
        put_permanent(&mut g, &db, PlayerId::P0, "Lands of Ice", false);
        put_permanent(&mut g, &db, PlayerId::P0, "Sand Dunes", false);

        // Auto-tap preview & manual tap + UndoManaTap
        g.players[0].hand.push(dunes);
        let preview = g.preview_auto_tap_for_hand_card(&db, PlayerId::P0, 0, 0);
        assert!(preview.is_some());

        g.apply_action(
            &db,
            Action::TapForEssence {
                permanent_id: l1,
                option_index: 0,
                any_choice: None,
            },
        )
        .unwrap();
        assert_eq!(g.players[0].essence.frost, 1);
        assert!(g.permanent(l1).unwrap().tapped);

        g.apply_action(&db, Action::UndoManaTap).unwrap();
        assert_eq!(g.players[0].essence.frost, 0);
        assert!(!g.permanent(l1).unwrap().tapped);
        assert_eq!(
            g.apply_action(&db, Action::UndoManaTap),
            Err(RuleViolation::NothingToUndo)
        );

        // Crystal Store (capped at 3) and Amplified spell spending 1 Crystal
        g.store_crystals(&db, PlayerId::P0, 5);
        assert_eq!(g.players[0].crystals, 3);
        let shatter = db.get_by_name("Shatter the Reserve").unwrap();
        g.players[0].hand.clear();
        g.players[0].hand.push(shatter.id.clone());
        let hand_before = g.players[0].hand.len();
        g.apply_action(
            &db,
            Action::CastSpell {
                hand_index: 0,
                chosen_x: 0,
                mode: 0,
                target: TargetChoice::None,
            },
        )
        .unwrap();
        // Shatter the Reserve spends 1 Crystal for Amplified, then executes 'Store 1' -> 3 - 1 + 1 = 3
        assert_eq!(g.players[0].crystals, 3);
        assert_eq!(g.players[0].hand.len(), hand_before - 1 + 2);

        // Event stream was populated and drains cleanly
        let events = g.drain_events();
        assert!(!events.is_empty());
        assert!(g.drain_events().is_empty());
        let stats = crate::stats::MatchStats::compute(
            &db,
            &g,
            PlayerId::P0,
            30,
            crate::stats::ProgressionSnapshot::default(),
        );
        assert_eq!((stats.crystals_stored, stats.crystals_spent), (4, 1));
        assert_eq!(stats.spells_cast, 1);

        // Smart auto-pass & full_control toggle
        let stops = PhaseStops {
            full_control: true,
            ..Default::default()
        };
        assert!(!g.should_auto_pass(&db, PlayerId::P0, &stops));

        // Turn timer / rope state machine
        let mut timer = TurnTimerState::new(TurnTimerConfig {
            normal_secs: 30,
            rope_secs: 15,
            max_extensions: 2,
        });
        assert!(matches!(
            timer.tick(20),
            TurnTimerStatus::Normal {
                secs_until_rope: 10
            }
        ));
        assert!(matches!(
            timer.tick(15),
            TurnTimerStatus::Roping { remaining_secs: 10 }
        ));
        assert!(matches!(
            timer.tick(10),
            TurnTimerStatus::Roping { remaining_secs: 15 }
        ));
        assert_eq!(timer.tick(15), TurnTimerStatus::TimedOut);

        // Bulk AttackWithAll + NoBlocks
        let orc = put_permanent(&mut g, &db, PlayerId::P0, "Orc Foot Soldiers", false);
        g.phase = Phase::BattleDeclareAttackers;
        g.priority_player = PlayerId::P0;
        assert_eq!(g.legal_attackers(&db, PlayerId::P0), vec![orc]);
        g.apply_action(&db, Action::AttackWithAll).unwrap();
        assert_eq!(g.phase, Phase::BattleDeclareBlockers);
        g.apply_action(&db, Action::NoBlocks).unwrap();
        assert_eq!(g.players[1].life, 17);
    }
}
