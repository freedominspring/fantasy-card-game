//! Automated campaign opponent deck-builder for Prologue + Chapters 1–5 (including bosses).
//!
//! Builds legal, 40-card themed decks tailored to each chapter's faction and
//! difficulty tier (Folk-only Prologue tutorials up to Renowned/Crown boss decks).

use fcg_core::card::{CardDatabase, CardType, Faction, Rarity};
use fcg_core::deck::{validate_deck, DECK_SIZE};

/// Build a legal 40-card campaign opponent deck for `chapter` (0 = Prologue, 1..=5 = Chapters 1..5).
pub fn build_campaign_opponent_deck(db: &CardDatabase, chapter: u8, is_boss: bool) -> Vec<String> {
    let (primary, secondary, max_rarity) = match chapter {
        0 => (Faction::Dawn, None, Rarity::Folk),
        1 => (
            Faction::Verdant,
            None,
            if is_boss {
                Rarity::Renowned
            } else {
                Rarity::Choice
            },
        ),
        2 => (
            Faction::Frost,
            None,
            if is_boss {
                Rarity::Renowned
            } else {
                Rarity::Choice
            },
        ),
        3 => (
            Faction::Ember,
            None,
            if is_boss {
                Rarity::Crown
            } else {
                Rarity::Renowned
            },
        ),
        4 => (
            Faction::Dawn,
            None,
            if is_boss {
                Rarity::Crown
            } else {
                Rarity::Renowned
            },
        ),
        _ => (
            Faction::Shadow,
            if is_boss { Some(Faction::Ember) } else { None },
            Rarity::Crown,
        ),
    };

    let mut deck = Vec::with_capacity(DECK_SIZE);

    // 17 Basic Lands (split 11 / 6 for dual-faction final boss)
    if let Some(sec) = secondary {
        if let Some(l1) = db.basic_land_for(primary) {
            for _ in 0..11 {
                deck.push(l1.id.clone());
            }
        }
        if let Some(l2) = db.basic_land_for(sec) {
            for _ in 0..6 {
                deck.push(l2.id.clone());
            }
        }
    } else if let Some(l1) = db.basic_land_for(primary) {
        for _ in 0..17 {
            deck.push(l1.id.clone());
        }
    }

    let allowed = |factions: &[Faction], rarity: Rarity| {
        if rarity > max_rarity || rarity == Rarity::Basic {
            return false;
        }
        if let Some(sec) = secondary {
            factions
                .iter()
                .all(|&f| f == primary || f == sec || f == Faction::Colorless)
        } else {
            factions
                .iter()
                .all(|&f| f == primary || f == Faction::Colorless)
        }
    };

    // Prioritize higher-rarity signature cards for bosses, smooth curve for regular encounters
    let mut soldiers: Vec<_> = db
        .all()
        .iter()
        .filter(|c| c.card_type == CardType::Soldier && allowed(&c.factions, c.rarity))
        .collect();
    soldiers.sort_by_key(|c| {
        let rar_prio = if is_boss {
            std::cmp::Reverse(c.rarity as u8)
        } else {
            std::cmp::Reverse(0)
        };
        (c.cost.total(1), rar_prio, c.id.clone())
    });

    let mut spells: Vec<_> = db
        .all()
        .iter()
        .filter(|c| c.card_type == CardType::Spell && allowed(&c.factions, c.rarity))
        .collect();
    spells.sort_by_key(|c| (c.cost.total(1), c.id.clone()));

    let mut relics: Vec<_> = db
        .all()
        .iter()
        .filter(|c| c.card_type == CardType::Relic && allowed(&c.factions, c.rarity))
        .collect();
    relics.sort_by_key(|c| (c.cost.total(1), c.id.clone()));

    let try_add = |deck: &mut Vec<String>, id: &str, limit: usize| -> bool {
        if deck.len() >= DECK_SIZE {
            return false;
        }
        if deck.iter().filter(|x| x.as_str() == id).count() < limit {
            deck.push(id.to_string());
            true
        } else {
            false
        }
    };

    // 15 Soldiers across mana costs 1..=6
    let mut s_added = 0;
    for target_cost in [1u32, 2, 2, 3, 3, 4, 4, 5, 6] {
        for s in soldiers.iter().filter(|c| c.cost.total(1) == target_cost) {
            if s_added >= 15 {
                break;
            }
            let limit = s.deck_limit.unwrap_or(3).min(2) as usize;
            if try_add(&mut deck, &s.id, limit) {
                s_added += 1;
            }
        }
    }

    // 5 Spells
    for sp in spells.iter().filter(|c| c.cost.total(1) <= 4).take(5) {
        let limit = sp.deck_limit.unwrap_or(3) as usize;
        try_add(&mut deck, &sp.id, limit);
    }

    // 3 Relics
    for rl in relics.iter().filter(|c| c.cost.total(1) <= 4).take(3) {
        let limit = rl.deck_limit.unwrap_or(3) as usize;
        try_add(&mut deck, &rl.id, limit);
    }

    // Fill any remaining slots to reach exactly 40
    for s in &soldiers {
        if deck.len() >= DECK_SIZE {
            break;
        }
        let limit = s.deck_limit.unwrap_or(3) as usize;
        try_add(&mut deck, &s.id, limit);
    }

    debug_assert!(validate_deck(db, &deck).is_ok());
    deck
}
