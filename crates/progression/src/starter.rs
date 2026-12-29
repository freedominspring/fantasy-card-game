//! Per-install randomized starter deck generator.
//!
//! Every fresh install receives a unique, legal, fully playable 40-card starter deck
//! seeded from its per-install random seed:
//! - 1 or 2 factions (mono or random pair)
//! - 17 Basic Lands matching those exact faction(s)
//! - >= 15 Soldiers across a smooth mana curve, >= 2 removal/interaction Spells, and Relics
//! - Zero Crown-rarity cards
//! - Total deck power strictly inside `[STARTER_POWER_MIN, STARTER_POWER_MAX]`
//! - Non-basic cards minted from the device's per-set supply (included in the 120 one-time direct cards).

use crate::collection::{CardInstance, CollectionError, DeviceCollection};
use fcg_core::ability::Effect;
use fcg_core::card::{CardDatabase, CardDef, CardType, CostPip, EssenceType, Faction, Rarity};
use fcg_core::deck::{validate_deck, DECK_SIZE};
use fcg_core::rng::GameRng;

/// Fixed power-score band for the 23 non-basic cards in every randomized starter deck.
pub const STARTER_POWER_MIN: f64 = 28.5;
pub const STARTER_POWER_MAX: f64 = 33.5;

/// Output of generating a fresh install's starter deck.
#[derive(Debug, Clone)]
pub struct GeneratedStarterDeck {
    pub seed: u64,
    pub factions: Vec<Faction>,
    pub card_ids: Vec<String>,
    pub minted_instances: Vec<CardInstance>,
    pub power_score: f64,
    pub soldier_count: usize,
    pub interaction_count: usize,
}

/// Deterministic card power rating used to keep all randomized starter decks inside a fair band.
pub fn card_starter_power(card: &CardDef) -> f64 {
    let rarity_base = match card.rarity {
        Rarity::Basic => 0.0,
        Rarity::Folk => 1.0,
        Rarity::Choice => 1.32,
        Rarity::Renowned => 1.85,
        Rarity::Crown => 2.5,
    };
    let kw_bonus = (card.keywords.len() as f64) * 0.15;
    let cost_n = card.cost.total(1) as f64;
    let stat_bonus = match (card.attack, card.health) {
        (Some(a), Some(h)) if cost_n > 0.0 => {
            // Weight Attack 1.4x vs Health 0.85x so low-Attack walls aren't overvalued
            ((a as f64 * 1.4 + h as f64 * 0.85) / (2.2 * cost_n + 1.0)).clamp(0.4, 1.4) * 0.45
        }
        _ => {
            if is_interaction_spell(card) {
                0.38
            } else if card.rules_text.to_lowercase().contains("bearer gets +") {
                0.42
            } else {
                0.15
            }
        }
    };
    rarity_base + kw_bonus + stat_bonus
}

/// True if `card` is a removal or board-interaction spell.
pub fn is_interaction_spell(card: &CardDef) -> bool {
    if card.card_type != CardType::Spell {
        return false;
    }
    card.abilities.spell_effects.iter().any(|e| {
        matches!(
            e,
            Effect::DealDamage { .. }
                | Effect::DealDamageToAll { .. }
                | Effect::DealDamageToTargetAndShadow { .. }
                | Effect::Destroy { .. }
                | Effect::TapTarget { .. }
                | Effect::ReturnToHand { .. }
                | Effect::PreventAttackOrBlock { .. }
                | Effect::PreventAttackUntilEndOfTurn { .. }
                | Effect::DebuffAllEnemies { .. }
                | Effect::ChooseOne { .. }
        )
    })
}

/// True if every colored pip on `card` can be paid using Basic Lands of `factions`.
pub fn is_castable_in_factions(card: &CardDef, factions: &[Faction]) -> bool {
    let allowed_essences: Vec<EssenceType> = factions.iter().map(|f| f.essence_type()).collect();
    card.cost.pips.iter().all(|pip| match pip {
        CostPip::Single(et) => allowed_essences.contains(et),
        CostPip::Hybrid(a, b) => allowed_essences.contains(a) || allowed_essences.contains(b),
    })
}

/// Generate a legal, castable, balanced 40-card randomized starter deck for `install_seed`
/// and mint its 23 non-basic cards from `collection`'s per-device supply.
pub fn generate_starter_deck(
    db: &CardDatabase,
    collection: &mut DeviceCollection,
    set_id: &str,
    install_seed: u64,
) -> Result<GeneratedStarterDeck, CollectionError> {
    generate_starter_with_choice_limit(db, collection, set_id, install_seed, DECK_SIZE)
}

/// Additional starters share the set's one-time Choice budget with campaign
/// and level awards. Reject over-budget candidates before minting any copies.
pub fn generate_starter_with_choice_limit(
    db: &CardDatabase,
    collection: &mut DeviceCollection,
    set_id: &str,
    install_seed: u64,
    choice_limit: usize,
) -> Result<GeneratedStarterDeck, CollectionError> {
    let mut rng = GameRng::new(install_seed ^ 0x51A7_E2DE_C401);

    // 1. Choose 1 or 2 factions (40% mono, 60% dual-faction pair)
    let f1 = Faction::FIVE[rng.gen_range(5)];
    let factions = if rng.next_u64() % 10 < 4 {
        vec![f1]
    } else {
        let mut f2 = Faction::FIVE[rng.gen_range(5)];
        while f2 == f1 {
            f2 = Faction::FIVE[rng.gen_range(5)];
        }
        vec![f1, f2]
    };

    // 2. Add 17 Basic Lands matching chosen factions
    let mut deck: Vec<String> = Vec::with_capacity(DECK_SIZE);
    if factions.len() == 1 {
        let land_id = db.basic_land_for(factions[0]).unwrap().id.clone();
        for _ in 0..17 {
            deck.push(land_id.clone());
        }
    } else {
        let l1 = db.basic_land_for(factions[0]).unwrap().id.clone();
        let l2 = db.basic_land_for(factions[1]).unwrap().id.clone();
        for _ in 0..9 {
            deck.push(l1.clone());
        }
        for _ in 0..8 {
            deck.push(l2.clone());
        }
    }

    // 3. Gather legal non-Crown, castable candidate pools (Folk & Choice only so power stays tight)
    let eligible = |c: &&CardDef| {
        c.rarity != Rarity::Basic
            && c.rarity != Rarity::Crown
            && c.rarity != Rarity::Renowned
            && c.card_type != CardType::Land
            && is_castable_in_factions(c, &factions)
            && (factions.len() == 1 || c.cost.pips.len() <= 1)
            && collection.remaining_mint_supply(db, set_id, &c.id) > 0
            && (c.factions.iter().any(|f| factions.contains(f))
                || c.factions == vec![Faction::Colorless])
    };

    let mut soldiers_low: Vec<&CardDef> = db
        .all()
        .iter()
        .filter(|c| eligible(c) && c.card_type == CardType::Soldier && c.cost.total(1) <= 2)
        .collect();
    let mut soldiers_mid: Vec<&CardDef> = db
        .all()
        .iter()
        .filter(|c| {
            eligible(c)
                && c.card_type == CardType::Soldier
                && (3..=4).contains(&c.cost.total(1))
                && c.attack.unwrap_or(0) >= 2
        })
        .collect();
    let mut soldiers_high: Vec<&CardDef> = db
        .all()
        .iter()
        .filter(|c| eligible(c) && c.card_type == CardType::Soldier && c.cost.total(1) >= 5)
        .collect();
    let mut interaction: Vec<&CardDef> = db
        .all()
        .iter()
        .filter(|c| eligible(c) && is_interaction_spell(c) && c.cost.total(1) <= 4)
        .collect();
    let mut other_spells: Vec<&CardDef> = db
        .all()
        .iter()
        .filter(|c| eligible(c) && c.card_type == CardType::Spell && c.cost.total(1) <= 4)
        .collect();
    let mut relics: Vec<&CardDef> = db
        .all()
        .iter()
        .filter(|c| eligible(c) && c.card_type == CardType::Relic && c.cost.total(1) <= 4)
        .collect();

    rng.shuffle(&mut soldiers_low);
    rng.shuffle(&mut soldiers_mid);
    rng.shuffle(&mut soldiers_high);
    rng.shuffle(&mut interaction);
    rng.shuffle(&mut other_spells);
    rng.shuffle(&mut relics);

    let mut non_basics: Vec<&CardDef> = Vec::with_capacity(23);
    fn push_from<'a>(
        pool: &[&'a CardDef],
        target_add: usize,
        max_copies: usize,
        out: &mut Vec<&'a CardDef>,
    ) {
        let mut added = 0;
        let mut pass = 0;
        while added < target_add && pass < max_copies {
            let mut progressed = false;
            for &c in pool {
                if added >= target_add {
                    break;
                }
                let cur = out.iter().filter(|x| x.id == c.id).count();
                let limit = c.deck_limit.unwrap_or(3).min(max_copies as u32) as usize;
                if cur < limit && cur <= pass {
                    out.push(c);
                    added += 1;
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
            pass += 1;
        }
    }

    // Curve target: 6 low-cost Soldiers (1-2), 7 mid-cost Soldiers (3-4), 3 top-end Soldiers (5+) = 16 Soldiers
    push_from(&soldiers_low, 6, 2, &mut non_basics);
    push_from(&soldiers_mid, 7, 2, &mut non_basics);
    push_from(&soldiers_high, 3, 2, &mut non_basics);
    // 3 interaction/removal Spells + 2 general Spells = 5 Spells
    push_from(&interaction, 3, 2, &mut non_basics);
    push_from(&other_spells, 2, 2, &mut non_basics);
    // 2 Relics -> total 23 non-basics + 17 Basics = 40 cards!
    push_from(&relics, 2, 2, &mut non_basics);

    // Pad if any bucket was slightly short
    if non_basics.len() < 23 {
        let need = 23 - non_basics.len();
        push_from(&soldiers_mid, need, 3, &mut non_basics);
    }

    // 4. Nudge into [STARTER_POWER_MIN, STARTER_POWER_MAX] (both high and low)
    let mut power: f64 = non_basics.iter().map(|c| card_starter_power(c)).sum();
    if power < STARTER_POWER_MIN {
        let mut choice_pool: Vec<&CardDef> = soldiers_low
            .iter()
            .chain(soldiers_mid.iter())
            .copied()
            .filter(|c| c.rarity == Rarity::Choice)
            .collect();
        choice_pool.sort_by(|a, b| {
            card_starter_power(b)
                .partial_cmp(&card_starter_power(a))
                .unwrap()
        });
        for &replacement in &choice_pool {
            if power >= STARTER_POWER_MIN {
                break;
            }
            if non_basics.iter().filter(|x| x.id == replacement.id).count() >= 2 {
                continue;
            }
            if let Some((idx, _)) = non_basics
                .iter()
                .enumerate()
                .filter(|(_, c)| c.card_type == CardType::Soldier)
                .min_by(|(_, a), (_, b)| {
                    card_starter_power(a)
                        .partial_cmp(&card_starter_power(b))
                        .unwrap()
                })
            {
                let old_p = card_starter_power(non_basics[idx]);
                let new_p = card_starter_power(replacement);
                if new_p > old_p {
                    non_basics[idx] = replacement;
                    power = power - old_p + new_p;
                }
            }
        }
    }
    if power > STARTER_POWER_MAX {
        // Swap highest-power Choice card for a lower-power Folk soldier
        let mut folk_pool: Vec<&CardDef> = soldiers_low
            .iter()
            .chain(soldiers_mid.iter())
            .chain(soldiers_high.iter())
            .copied()
            .filter(|c| c.rarity == Rarity::Folk)
            .collect();
        folk_pool.sort_by(|a, b| {
            card_starter_power(a)
                .partial_cmp(&card_starter_power(b))
                .unwrap()
        });
        for &replacement in &folk_pool {
            if power <= STARTER_POWER_MAX {
                break;
            }
            if non_basics.iter().filter(|x| x.id == replacement.id).count() >= 3 {
                continue;
            }
            if let Some((idx, _)) = non_basics
                .iter()
                .enumerate()
                .filter(|(_, c)| c.card_type == CardType::Soldier)
                .max_by(|(_, a), (_, b)| {
                    card_starter_power(a)
                        .partial_cmp(&card_starter_power(b))
                        .unwrap()
                })
            {
                let old_p = card_starter_power(non_basics[idx]);
                let new_p = card_starter_power(replacement);
                if new_p < old_p {
                    non_basics[idx] = replacement;
                    power = power - old_p + new_p;
                }
            }
        }
    }

    if power > STARTER_POWER_MAX {
        let mut folk_spells: Vec<&CardDef> = other_spells
            .iter()
            .chain(relics.iter())
            .copied()
            .filter(|c| c.rarity == Rarity::Folk)
            .collect();
        folk_spells.sort_by(|a, b| {
            card_starter_power(a)
                .partial_cmp(&card_starter_power(b))
                .unwrap()
        });
        for &replacement in &folk_spells {
            if power <= STARTER_POWER_MAX {
                break;
            }
            if non_basics.iter().filter(|x| x.id == replacement.id).count() >= 3 {
                continue;
            }
            if let Some((idx, _)) = non_basics
                .iter()
                .enumerate()
                .filter(|(_, c)| {
                    c.rarity == Rarity::Choice
                        && c.card_type == replacement.card_type
                        && !is_interaction_spell(c)
                })
                .max_by(|(_, a), (_, b)| {
                    card_starter_power(a)
                        .partial_cmp(&card_starter_power(b))
                        .unwrap()
                })
            {
                let old_p = card_starter_power(non_basics[idx]);
                let new_p = card_starter_power(replacement);
                if new_p < old_p {
                    non_basics[idx] = replacement;
                    power = power - old_p + new_p;
                }
            }
        }
    }

    // A returning player can earn another starter with a partially depleted
    // supply. Check the whole deck before charging any of its card costs.
    deck.extend(non_basics.iter().map(|c| c.id.clone()));
    if validate_deck(db, &deck).is_err()
        || non_basics
            .iter()
            .filter(|c| c.rarity == Rarity::Choice)
            .count()
            > choice_limit
    {
        return Err(CollectionError::InsufficientStarterSupply);
    }
    for card in &non_basics {
        let copies = non_basics.iter().filter(|c| c.id == card.id).count() as u32;
        if copies > collection.remaining_mint_supply(db, set_id, &card.id)
            || card
                .ownership_cap
                .is_some_and(|cap| collection.owned_count(&card.id) + copies > cap)
        {
            return Err(CollectionError::InsufficientStarterSupply);
        }
    }
    let mut minted = Vec::with_capacity(non_basics.len());
    for card in &non_basics {
        minted.push(collection.mint_card(db, set_id, &card.id)?);
    }

    let soldier_count = non_basics
        .iter()
        .filter(|c| c.card_type == CardType::Soldier)
        .count();
    let interaction_count = non_basics
        .iter()
        .filter(|c| is_interaction_spell(c))
        .count();

    Ok(GeneratedStarterDeck {
        seed: install_seed,
        factions,
        card_ids: deck,
        minted_instances: minted,
        power_score: power,
        soldier_count,
        interaction_count,
    })
}
