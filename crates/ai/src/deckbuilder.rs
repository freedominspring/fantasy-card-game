//! AI constructed deck builder for fair faction and dual-faction balance benchmarks.
//!
//! Instead of taking naive lowest-ID cards, this builder scores every eligible card
//! by stats-for-cost, keywords, interaction/removal utility, and synergy, then
//! assembles a legal, curve-balanced 40-card constructed deck.

use fcg_core::card::{CardDatabase, CardDef, CardType, Faction, Keyword, Rarity};
use fcg_core::deck::validate_deck;

/// Score how strong a card is for constructed play.
pub fn score_card_for_constructed(c: &CardDef) -> f64 {
    let cost = c.cost.total(1) as f64;
    let denom = cost + 1.0;

    let rarity_bonus = match c.rarity {
        Rarity::Basic => 0.0,
        Rarity::Folk => 0.0,
        Rarity::Choice => 0.35,
        Rarity::Renowned => 0.70,
        Rarity::Crown => 1.05,
    };

    match c.card_type {
        CardType::Soldier => {
            let atk = c.attack.unwrap_or(0) as f64;
            let hp = c.health.unwrap_or(0) as f64;
            let kw_score: f64 = c
                .keywords
                .iter()
                .map(|k| match k {
                    Keyword::Twinblow => 2.6,
                    Keyword::Skyborne => 1.8,
                    Keyword::Siphon => 1.6,
                    Keyword::Vanguard => 1.4,
                    Keyword::Nightveil => 1.3,
                    Keyword::Rush => 1.2,
                    Keyword::Overwhelm => 1.1,
                    Keyword::Mend => 1.1,
                    Keyword::Duelist => 1.0,
                    Keyword::Nimble => 0.9,
                    Keyword::Lookout => 0.6,
                    Keyword::Bulwark => 0.5,
                })
                .sum();
            let rules_bonus = rules_text_bonus(&c.rules_text);
            (atk * 1.65 + hp * 1.05 + kw_score + rules_bonus * 0.75) / (cost + 1.4)
                + rarity_bonus * 0.45
        }
        CardType::Spell => {
            let rules_bonus = rules_text_bonus(&c.rules_text);
            (2.2 + rules_bonus * 1.35) / denom + rarity_bonus * 0.5
        }
        CardType::Relic => {
            let equip = c.equip_cost.unwrap_or(0) as f64;
            let rules_bonus = rules_text_bonus(&c.rules_text);
            (1.8 + rules_bonus * 1.2) / (denom + equip * 0.5) + rarity_bonus * 0.45
        }
        CardType::Land => {
            let lower = c.rules_text.to_lowercase();
            let mut s = 1.0;
            if lower.contains("enters play tapped") {
                s -= 0.4;
            }
            if lower.contains("draw") || lower.contains("store") || lower.contains("token") {
                s += 0.9;
            }
            s
        }
    }
}

fn rules_text_bonus(text: &str) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let lower = text.to_lowercase();
    let mut b = 0.0;
    if lower.contains("destroy target soldier") || lower.contains("exile target soldier") {
        b += 4.5;
    } else if lower.contains("destroy target relic") || lower.contains("exile target relic") {
        b += 0.6;
    } else if lower.contains("destroy target") || lower.contains("exile target") {
        b += 3.5;
    }
    if lower.contains("deal ") && lower.contains(" damage") && !lower.contains("unable to deal") {
        b += 3.2;
    }
    if lower.contains("draw ") {
        b += 2.6;
    }
    if lower.contains("create ") && lower.contains("token") {
        b += if lower.contains("4 ")
            || lower.contains("four ")
            || lower.contains("three ")
            || lower.contains("3 ")
        {
            5.2
        } else if lower.contains("two ") || lower.contains("2 ") {
            3.8
        } else {
            2.4
        };
    }
    if lower.contains("return target") && lower.contains("hand") {
        b += 2.2;
    }
    if lower.contains("bearer gets +3") || lower.contains("bearer gets +4") {
        b += 5.5;
    } else if lower.contains("bearer gets +2") {
        b += 4.5;
    } else if lower.contains("bearer gets +1/+") || lower.contains("bearer gets +1 attack") {
        b += 3.5;
    } else if lower.contains("soldiers you control get +") {
        b += 4.5;
    } else if lower.contains("gets +") || lower.contains("get +") {
        b += 2.2;
    }
    if lower.contains("gets -") || lower.contains("get -") {
        b += 2.5;
    }
    if lower.contains("counter target") {
        b += 2.4;
    }
    if lower.contains("can't attack or block until the end of your next turn")
        && !lower.contains("attack 2 or less")
    {
        b += 2.2;
    }
    if lower.contains("gain ") && lower.contains(" life") {
        b += 0.5;
    }
    if lower.contains("store ") {
        b += 1.3;
    }
    if lower.contains("amplified:") {
        b += 1.4;
    }
    if (lower.contains("enters play") || lower.contains("whenever "))
        && !lower.contains("gain 1 life")
    {
        b += 1.0;
    }
    b
}

fn is_interaction_spell(c: &CardDef) -> bool {
    if c.card_type != CardType::Spell {
        return false;
    }
    let lower = c.rules_text.to_lowercase();
    (lower.contains("deal ")
        && lower.contains(" damage")
        && !lower.contains("unable to deal")
        && lower.contains("soldier"))
        || lower.contains("destroy target soldier")
        || lower.contains("exile target soldier")
        || lower.contains("destroy all")
        || lower.contains("return target")
        || lower.contains("gets -")
        || lower.contains("tap target")
        || lower.contains("counter target")
        || lower.contains("can't attack or block until the end of your next turn")
}

/// Build a strong, curve-balanced 40-card constructed deck for 1 or 2 factions.
/// Uses the highest-scoring eligible cards in each curve bucket while respecting
/// deck copy limits (3 non-Crown, 2 Crown) and 17-land mana bases.
pub fn build_constructed_deck(db: &CardDatabase, factions: &[Faction]) -> Vec<String> {
    assert!(
        !factions.is_empty() && factions.len() <= 2,
        "Constructed deck requires 1 or 2 factions"
    );

    let eligible = |c: &CardDef| -> bool {
        if c.is_basic_land() || c.card_type == CardType::Land {
            return false;
        }
        c.factions
            .iter()
            .all(|f| *f == Faction::Colorless || factions.contains(f))
    };

    let mut deck: Vec<String> = Vec::with_capacity(40);

    // 1. Mana base: 17 Lands
    if factions.len() == 1 {
        let f = factions[0];
        if let Some(basic) = db.basic_land_for(f) {
            for _ in 0..17 {
                deck.push(basic.id.clone());
            }
        }
    } else {
        // Include up to 2 copies of the best matching dual land (if any), rest split basics
        let mut dual_lands: Vec<&CardDef> = db
            .all()
            .iter()
            .filter(|c| {
                c.card_type == CardType::Land
                    && !c.is_basic_land()
                    && c.factions.len() == 2
                    && c.factions.iter().all(|f| factions.contains(f))
            })
            .collect();
        dual_lands.sort_by(|a, b| {
            score_card_for_constructed(b)
                .partial_cmp(&score_card_for_constructed(a))
                .unwrap()
                .then_with(|| a.id.cmp(&b.id))
        });
        let mut lands_added = 0usize;
        for dl in dual_lands.iter().take(2) {
            for _ in 0..2 {
                if lands_added < 4 {
                    deck.push(dl.id.clone());
                    lands_added += 1;
                }
            }
        }
        let rem = 17 - lands_added;
        let first_n = rem.div_ceil(2);
        let second_n = rem - first_n;
        if let Some(b0) = db.basic_land_for(factions[0]) {
            for _ in 0..first_n {
                deck.push(b0.id.clone());
            }
        }
        if let Some(b1) = db.basic_land_for(factions[1]) {
            for _ in 0..second_n {
                deck.push(b1.id.clone());
            }
        }
    }

    // Prefer faction cards over colorless unless colorless is strictly stronger
    let card_rank = |c: &CardDef| -> f64 {
        let mut s = score_card_for_constructed(c);
        if c.factions == vec![Faction::Colorless] {
            s -= 0.4;
        }
        if factions.len() == 2 && c.factions.len() == 2 {
            s += 0.3;
        }
        s
    };

    let sorted_pool = |pred: &dyn Fn(&CardDef) -> bool| -> Vec<&CardDef> {
        let mut v: Vec<&CardDef> = db.all().iter().filter(|c| eligible(c) && pred(c)).collect();
        v.sort_by(|a, b| {
            card_rank(b)
                .partial_cmp(&card_rank(a))
                .unwrap()
                .then_with(|| a.id.cmp(&b.id))
        });
        v
    };

    let soldiers_low = sorted_pool(&|c| c.card_type == CardType::Soldier && c.cost.total(1) <= 2);
    let soldiers_mid =
        sorted_pool(&|c| c.card_type == CardType::Soldier && (3..=4).contains(&c.cost.total(1)));
    let soldiers_high = sorted_pool(&|c| c.card_type == CardType::Soldier && c.cost.total(1) >= 5);
    let interaction = sorted_pool(&|c| is_interaction_spell(c) && c.cost.total(1) <= 5);
    let other_spells = sorted_pool(&|c| c.card_type == CardType::Spell && c.cost.total(1) <= 5);
    let relics = sorted_pool(&|c| c.card_type == CardType::Relic && c.cost.total(1) <= 5);

    fn push_best<'a>(
        pool: &[&'a CardDef],
        target: usize,
        max_per_card: usize,
        out: &mut Vec<String>,
    ) {
        let mut added = 0usize;
        for &c in pool {
            if added >= target {
                break;
            }
            let limit = c.deck_limit.unwrap_or(3).min(max_per_card as u32) as usize;
            let cur = out.iter().filter(|id| id.as_str() == c.id.as_str()).count();
            let take = (limit.saturating_sub(cur)).min(target - added);
            for _ in 0..take {
                out.push(c.id.clone());
                added += 1;
            }
        }
    }

    // Constructed 23 non-basic slots:
    // 6 low-cost Soldiers (1-2), 7 mid-cost Soldiers (3-4), 3 high-cost Soldiers (5+) = 16 Soldiers
    // 3 interaction/removal Spells + 2 general Spells = 5 Spells
    // 2 Relics = 2 Relics
    push_best(&soldiers_low, 6, 3, &mut deck);
    push_best(&soldiers_mid, 7, 3, &mut deck);
    push_best(&soldiers_high, 3, 2, &mut deck);
    push_best(&interaction, 3, 3, &mut deck);
    push_best(&other_spells, 2, 2, &mut deck);
    push_best(&relics, 2, 2, &mut deck);

    if deck.len() < 40 {
        let rem = 40 - deck.len();
        push_best(&soldiers_mid, rem, 3, &mut deck);
    }

    debug_assert!(
        validate_deck(db, &deck).is_ok(),
        "Constructed deck for {:?} failed validation: {:?}",
        factions,
        validate_deck(db, &deck)
    );
    deck
}
