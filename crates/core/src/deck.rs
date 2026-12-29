//! Deck construction rules and validation.
//!
//! Spec rules:
//! - Exactly 40 cards per deck.
//! - Up to 3 copies of any non-basic Folk, Choice, or Renowned card.
//! - Up to 2 copies of any Crown card.
//! - Unlimited copies of Basic Lands.

use crate::card::{CardDatabase, CardType, Faction, Rarity};
use std::collections::HashMap;
use thiserror::Error;

/// Exact required deck size from the design spec.
pub const DECK_SIZE: usize = 40;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DeckError {
    #[error("Deck must contain exactly {DECK_SIZE} cards, found {0}")]
    WrongSize(usize),
    #[error("Unknown card ID '{0}'")]
    UnknownCard(String),
    #[error("Card '{name}' ({id}) exceeds deck limit of {limit} (found {count})")]
    ExceedsCopyLimit {
        id: String,
        name: String,
        limit: u32,
        count: u32,
    },
}

/// Validate a 40-card deck list against the database and copy limits.
pub fn validate_deck(db: &CardDatabase, card_ids: &[String]) -> Result<(), DeckError> {
    if card_ids.len() != DECK_SIZE {
        return Err(DeckError::WrongSize(card_ids.len()));
    }
    let mut counts: HashMap<&str, u32> = HashMap::new();
    for id in card_ids {
        let card = db
            .get(id)
            .ok_or_else(|| DeckError::UnknownCard(id.clone()))?;
        let c = counts.entry(id.as_str()).or_insert(0);
        *c += 1;
        if !card.is_basic_land() {
            let limit = card.deck_limit.unwrap_or(match card.rarity {
                Rarity::Crown => 2,
                _ => 3,
            });
            if *c > limit {
                return Err(DeckError::ExceedsCopyLimit {
                    id: card.id.clone(),
                    name: card.name.clone(),
                    limit,
                    count: *c,
                });
            }
        }
    }
    Ok(())
}

/// Build a balanced, legal 40-card mono-faction deck (17 Lands, 15 Soldiers, 5 Spells, 3 Relics)
/// directly from `CardDatabase`, useful for quick matches, tests, and baseline simulations.
pub fn build_starter_deck(db: &CardDatabase, faction: Faction) -> Vec<String> {
    let mut deck = Vec::with_capacity(DECK_SIZE);

    // 17 Basic Lands
    if let Some(land) = db.basic_land_for(faction) {
        for _ in 0..17 {
            deck.push(land.id.clone());
        }
    }

    // Collect mono-faction cards sorted by cost for a smooth curve
    let mut soldiers: Vec<_> = db
        .all()
        .iter()
        .filter(|c| c.factions == vec![faction] && c.card_type == CardType::Soldier)
        .collect();
    soldiers.sort_by_key(|c| (c.cost.total(1), c.id.clone()));

    let mut spells: Vec<_> = db
        .all()
        .iter()
        .filter(|c| c.factions == vec![faction] && c.card_type == CardType::Spell)
        .collect();
    spells.sort_by_key(|c| (c.cost.total(1), c.id.clone()));

    let mut relics: Vec<_> = db
        .all()
        .iter()
        .filter(|c| c.factions == vec![faction] && c.card_type == CardType::Relic)
        .collect();
    relics.sort_by_key(|c| (c.cost.total(1), c.id.clone()));

    // Pick 15 Soldiers across the curve (costs 1..=5, 2 copies each where allowed)
    let mut added_soldiers = 0;
    for target_cost in [1u32, 2, 2, 3, 3, 4, 4, 5] {
        for s in soldiers.iter().filter(|c| c.cost.total(1) == target_cost) {
            if added_soldiers >= 15 {
                break;
            }
            let copies = if s.rarity == Rarity::Crown { 1 } else { 2 };
            for _ in 0..copies {
                if added_soldiers < 15 && deck.iter().filter(|id| *id == &s.id).count() < copies {
                    deck.push(s.id.clone());
                    added_soldiers += 1;
                }
            }
        }
    }

    // Pick 5 Spells
    for sp in spells.iter().filter(|c| c.cost.total(1) <= 4).take(5) {
        deck.push(sp.id.clone());
    }

    // Pick 3 Relics
    for rl in relics.iter().filter(|c| c.cost.total(1) <= 4).take(3) {
        deck.push(rl.id.clone());
    }

    // Pad with low-cost soldiers if needed to hit exactly 40
    for s in &soldiers {
        if deck.len() >= DECK_SIZE {
            break;
        }
        let limit = s.deck_limit.unwrap_or(3) as usize;
        if deck.iter().filter(|id| *id == &s.id).count() < limit {
            deck.push(s.id.clone());
        }
    }

    deck.truncate(DECK_SIZE);
    deck
}
