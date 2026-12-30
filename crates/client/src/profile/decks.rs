//! Saved deck lists are snapshots. Editing the active list never modifies a
//! snapshot, and loading or building a list never mints additional cards.
use super::*;
use fcg_core::card::{CardType, Faction};
use fcg_progression::starter::{is_castable_in_factions, is_interaction_spell};
use std::collections::HashMap;

/// Lands, Soldiers, Spells and Relics, in that order.
pub const DEFAULT_DECK_TARGETS: [usize; 4] = [17, 15, 5, 3];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedDeck {
    pub name: String,
    pub cards: Vec<String>,
}

pub(super) fn copy_limit(card: &CardDef) -> u32 {
    card.deck_limit
        .unwrap_or(if card.rarity == Rarity::Crown { 2 } else { 3 })
}

impl PlayerProfile {
    fn next_deck_name(&self, prefix: &str) -> String {
        let names: HashSet<_> = self
            .saved_decks
            .iter()
            .map(|d| d.name.to_ascii_lowercase())
            .collect();
        let mut index = self.saved_decks.len() + 1;
        loop {
            let candidate = format!("{prefix} {index}");
            if !names.contains(&candidate.to_ascii_lowercase()) {
                return candidate;
            }
            index += 1;
        }
    }

    /// Start a new list and preserve the current draft in the same save.
    /// Starter lists and existing snapshots are already recoverable.
    pub fn create_deck(
        &mut self,
        db: &CardDatabase,
        cards: Vec<String>,
    ) -> Result<Option<String>, String> {
        if !cards.is_empty() {
            self.check_deck(db, &cards)?;
        }
        let original_count = self.saved_decks.len();
        if !self.active_deck.is_empty()
            && !self.starter_decks.contains(&self.active_deck)
            && !self.saved_decks.iter().any(|d| d.cards == self.active_deck)
        {
            self.saved_decks.push(SavedDeck {
                name: self.next_deck_name("Previous deck"),
                cards: self.active_deck.clone(),
            });
        }
        let name = if cards.is_empty() {
            None
        } else {
            let name = self.next_deck_name("Deck");
            self.saved_decks.push(SavedDeck {
                name: name.clone(),
                cards: cards.clone(),
            });
            Some(name)
        };
        if let Err(error) = self.replace_active_deck(cards) {
            self.saved_decks.truncate(original_count);
            return Err(error);
        }
        Ok(name)
    }

    /// Validate the incoming card before offering to swap it into a full list.
    pub(crate) fn check_incoming(&self, db: &CardDatabase, id: &str) -> Result<(), String> {
        let card = db.get(id).ok_or_else(|| format!("Unknown card {id}"))?;
        if !card.is_basic_land() {
            let limit = copy_limit(card);
            let count = self.deck_count(id) as u32 + 1;
            if count > limit {
                return Err(format!("Maximum {limit} copies of {}.", card.name));
            }
            self.check_ownership(card, count)?;
        }
        Ok(())
    }

    /// A failed replacement never leaves the user with a 39-card list.
    pub fn swap_deck_card(
        &mut self,
        db: &CardDatabase,
        old: &str,
        new: &str,
    ) -> Result<(), String> {
        if old == new {
            return Err("Choose a different card to replace.".into());
        }
        self.check_incoming(db, new)?;
        let mut deck = self.active_deck.clone();
        *deck
            .iter_mut()
            .find(|id| *id == old)
            .ok_or("Card is no longer in your deck.")? = new.to_owned();
        self.replace_active_deck(deck)
    }

    fn check_deck_name(&self, name: &str, except: Option<usize>) -> Result<(), String> {
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err("Enter a deck name on one line.".into());
        }
        if self
            .saved_decks
            .iter()
            .enumerate()
            .any(|(i, d)| Some(i) != except && d.name.eq_ignore_ascii_case(name))
        {
            return Err(format!("A deck named {name} is already saved."));
        }
        Ok(())
    }

    /// Save the current list, including a work in progress, as a separate copy.
    pub fn save_deck_copy(&mut self, name: &str) -> Result<(), String> {
        if self.active_deck.is_empty() {
            return Err("Add a card before saving a deck.".into());
        }
        let mut name = name.trim().to_owned();
        if name.is_empty() {
            name = self.next_deck_name("Deck");
        }
        self.check_deck_name(&name, None)?;
        self.saved_decks.push(SavedDeck {
            name,
            cards: self.active_deck.clone(),
        });
        if let Err(error) = self.save_default() {
            self.saved_decks.pop();
            return Err(format!("Could not save deck. {error}"));
        }
        Ok(())
    }

    pub fn rename_saved_deck(&mut self, index: usize, name: &str) -> Result<(), String> {
        let name = name.trim();
        self.check_deck_name(name, Some(index))?;
        let saved = self
            .saved_decks
            .get_mut(index)
            .ok_or("Unknown saved deck.")?;
        let old = std::mem::replace(&mut saved.name, name.to_owned());
        if let Err(error) = self.save_default() {
            self.saved_decks[index].name = old;
            return Err(format!("Could not rename deck. {error}"));
        }
        Ok(())
    }

    pub fn delete_saved_deck(&mut self, index: usize) -> Result<(), String> {
        if index >= self.saved_decks.len() {
            return Err("Unknown saved deck.".into());
        }
        let deleted = self.saved_decks.remove(index);
        if let Err(error) = self.save_default() {
            self.saved_decks.insert(index, deleted);
            return Err(format!("Could not delete deck. {error}"));
        }
        Ok(())
    }

    pub fn load_saved_deck(&mut self, db: &CardDatabase, index: usize) -> Result<(), String> {
        let saved = self.saved_decks.get(index).ok_or("Unknown saved deck.")?;
        self.check_draft(db, &saved.cards)?;
        self.replace_active_deck(saved.cards.clone())
    }

    /// A draft can be short, but its cards must still be legal and owned.
    fn check_draft(&self, db: &CardDatabase, ids: &[String]) -> Result<(), String> {
        if ids.len() > DECK_SIZE {
            return Err(format!(
                "Remove {} cards from this deck first.",
                ids.len() - DECK_SIZE
            ));
        }
        let mut counts = HashMap::new();
        for id in ids {
            let card = db.get(id).ok_or_else(|| format!("Unknown card {id}"))?;
            if !card.is_basic_land() {
                let count = counts.entry(id).or_insert(0);
                *count += 1;
                if *count > copy_limit(card) {
                    return Err(format!("Too many copies of {}.", card.name));
                }
                self.check_ownership(card, *count)?;
            }
        }
        Ok(())
    }

    /// Keep all active copies of locked IDs and fill the other slots. An empty
    /// faction selection tries every single faction and pair, preferring a
    /// single faction when it can meet the requested balance equally well.
    pub fn auto_fill_deck(
        &mut self,
        db: &CardDatabase,
        factions: &[Faction],
        locked_ids: &HashSet<String>,
        targets: [usize; 4],
    ) -> Result<(), String> {
        let deck = self.preview_fill(db, factions, locked_ids, targets)?;
        self.replace_active_deck(deck)
    }

    pub(crate) fn preview_fill(
        &self,
        db: &CardDatabase,
        factions: &[Faction],
        locked_ids: &HashSet<String>,
        targets: [usize; 4],
    ) -> Result<Vec<String>, String> {
        if targets.iter().any(|&n| n > DECK_SIZE) || targets.iter().sum::<usize>() != DECK_SIZE {
            return Err(format!("Card targets must add up to {DECK_SIZE}."));
        }
        if factions.len() > 2
            || factions.contains(&Faction::Colorless)
            || (factions.len() == 2 && factions[0] == factions[1])
        {
            return Err("Choose one or two different factions.".into());
        }
        let locked: Vec<_> = self
            .active_deck
            .iter()
            .filter(|id| locked_ids.contains(*id))
            .cloned()
            .collect();
        self.check_draft(db, &locked)?;
        let fixed: Vec<_> = locked.iter().filter_map(|id| db.get(id)).collect();

        // Build a stable pool in card database order, limited by both the
        // number of physical copies available and the per-deck copy limit.
        let mut owned = HashMap::new();
        for card in &self.collection.owned {
            *owned.entry(card.card_id.as_str()).or_insert(0u32) += 1;
        }
        let mut pool = Vec::new();
        for card in db.all().iter().filter(|c| c.card_type != CardType::Land) {
            let copies = owned
                .get(card.id.as_str())
                .copied()
                .unwrap_or(0)
                .min(copy_limit(card));
            let used = locked.iter().filter(|id| **id == card.id).count();
            for _ in used..copies as usize {
                pool.push(card);
            }
        }

        let choices = if factions.is_empty() {
            let mut choices = Faction::FIVE.map(|f| vec![f]).to_vec();
            for (i, &a) in Faction::FIVE.iter().enumerate() {
                for &b in &Faction::FIVE[i + 1..] {
                    choices.push(vec![a, b]);
                }
            }
            choices
        } else {
            vec![factions.to_vec()]
        };
        let deck = choices
            .iter()
            .filter_map(|colors| fill(db, &pool, &fixed, colors, targets))
            .min_by_key(|(score, _)| *score)
            .map(|(_, deck)| deck)
            .ok_or(
                "Cannot fill this deck. Check locked cards, available cards and faction choices.",
            )?;
        self.check_deck(db, &deck)?;
        Ok(deck)
    }
}

fn kind(card: &CardDef) -> usize {
    match card.card_type {
        CardType::Land => 0,
        CardType::Soldier => 1,
        CardType::Spell => 2,
        CardType::Relic => 3,
    }
}

fn cost_slot(card: &CardDef) -> usize {
    card.cost.total(1).clamp(1, 7) as usize - 1
}

fn fill<'a>(
    db: &'a CardDatabase,
    pool: &[&'a CardDef],
    fixed: &[&'a CardDef],
    factions: &[Faction],
    targets: [usize; 4],
) -> Option<(usize, Vec<String>)> {
    let locked_lands = fixed
        .iter()
        .filter(|c| c.card_type == CardType::Land)
        .count();
    let land_budget = targets[0]
        .max(locked_lands)
        .min(DECK_SIZE - (fixed.len() - locked_lands));
    let fits = |card: &CardDef| {
        (card.card_type == CardType::Land || card.cost.total(1) as usize <= land_budget)
            && (card.is_faction(Faction::Colorless) || factions.iter().any(|&f| card.is_faction(f)))
            && is_castable_in_factions(card, factions)
    };
    if !fixed.iter().all(|card| fits(card)) {
        return None;
    }
    let mut available: Vec<_> = pool.iter().copied().filter(|c| fits(c)).collect();
    let mut selected = fixed.to_vec();
    let mut counts = [0usize; 4];
    // Default 23 non-land slots, grouped into costs 1 through 7+.
    let mut curve = [3i32, 6, 5, 4, 3, 1, 1];
    for card in fixed {
        counts[kind(card)] += 1;
        if card.card_type != CardType::Land {
            curve[cost_slot(card)] -= 1;
        }
    }
    let desired = DECK_SIZE - targets[0].max(counts[0]);
    while selected.len() - counts[0] < desired && !available.is_empty() {
        // Prioritize deficits by type, then curve, then interaction spells.
        // A missing type can be replaced by another owned non-land.
        let (index, _) = available.iter().enumerate().max_by_key(|(_, card)| {
            (
                counts[kind(card)] < targets[kind(card)],
                curve[cost_slot(card)],
                is_interaction_spell(card),
                !card.is_faction(Faction::Colorless),
            )
        })?;
        let card = available.swap_remove(index);
        counts[kind(card)] += 1;
        curve[cost_slot(card)] -= 1;
        selected.push(card);
    }
    // Never replace a playable list with mostly free lands just because the
    // selected factions have too few owned cards. The player can raise the
    // requested land count or choose a different faction.
    if selected.len() == counts[0] || selected.len() - counts[0] < desired {
        return None;
    }
    counts[0] += DECK_SIZE - selected.len();
    let distance = counts
        .into_iter()
        .zip(targets)
        .map(|(a, b)| a.abs_diff(b))
        .sum();
    fill_lands(db, &mut selected, factions)?;
    Some((
        distance,
        selected.into_iter().map(|c| c.id.clone()).collect(),
    ))
}

/// Count each pip in half units so a hybrid contributes evenly when both
/// factions are present. Keep enough sources for mandatory same-color costs.
fn fill_lands<'a>(
    db: &'a CardDatabase,
    selected: &mut Vec<&'a CardDef>,
    factions: &[Faction],
) -> Option<()> {
    let first = db.basic_land_for(factions[0])?;
    let Some(&other) = factions.get(1) else {
        selected.resize(DECK_SIZE, first);
        return Some(());
    };
    let second = db.basic_land_for(other)?;
    let mut basics = [0usize; 2];
    let mut demand = [0usize; 2];
    let mut minimum = [0usize; 2];
    for card in selected.iter() {
        let mut required = [0usize; 2];
        for (i, &faction) in factions.iter().enumerate() {
            if card.is_basic_land() && card.is_faction(faction) {
                basics[i] += 1;
            }
            for pip in &card.cost.pips {
                if pip.satisfied_by(faction.essence_type()) {
                    if pip.satisfied_by(factions[1 - i].essence_type()) {
                        demand[i] += 1;
                    } else {
                        demand[i] += 2;
                        required[i] += 1;
                    }
                }
            }
            minimum[i] = minimum[i].max(required[i]);
        }
    }
    let left = DECK_SIZE - selected.len();
    let total = left + basics[0] + basics[1];
    let needed = demand[0] + demand[1];
    let ideal = (total * demand[0] + needed / 2)
        .checked_div(needed)
        .unwrap_or(total.div_ceil(2));
    let low = minimum[0].saturating_sub(basics[0]);
    let high = left.checked_sub(minimum[1].saturating_sub(basics[1]))?;
    if low > high {
        return None;
    }
    let take = ideal.saturating_sub(basics[0]).clamp(low, high);
    selected.resize(selected.len() + take, first);
    selected.resize(DECK_SIZE, second);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::tests::test_path;

    fn database() -> CardDatabase {
        CardDatabase::from_json(include_str!("../../../../data/cards.json")).unwrap()
    }

    #[test]
    fn deck_preview_and_failed_creation_or_swap_preserve_existing_cards() {
        let db = database();
        let mut profile = PlayerProfile::new_fresh_install(&db, 2026);
        let before = profile.active_deck.clone();
        let candidate = profile
            .preview_fill(&db, &[], &HashSet::new(), DEFAULT_DECK_TARGETS)
            .unwrap();
        assert_eq!(profile.active_deck, before);
        let land = db.basic_land_for(Faction::Ember).unwrap();
        let old = before.iter().find(|id| **id != land.id).unwrap();
        profile.swap_deck_card(&db, old, &land.id).unwrap();
        assert_eq!(profile.active_deck.len(), DECK_SIZE);
        let changed = profile.active_deck.clone();
        assert_ne!(changed, before);
        profile.save_warning = Some("Writing disabled".into());
        assert!(profile.create_deck(&db, candidate).is_err());
        assert!(profile.saved_decks.is_empty());
        assert_eq!(profile.active_deck, changed);
        assert!(profile.swap_deck_card(&db, &land.id, old).is_err());
        assert_eq!(profile.active_deck, changed);
    }

    #[test]
    fn saved_drafts_are_independent_and_survive_rename_load_and_delete() {
        let db = database();
        let path = test_path();
        let mut profile = PlayerProfile::load_at(&db, path.clone(), 158);
        let original = profile.active_deck.clone();
        profile.save_deck_copy("  Campaign  ").unwrap();
        assert!(profile.save_deck_copy("campaign").is_err());
        profile.active_deck.pop();
        profile.save_deck_copy("").unwrap();
        assert_eq!(profile.saved_decks[0].name, "Campaign");
        assert_eq!(profile.saved_decks[1].name, "Deck 2");
        profile.rename_saved_deck(1, "Draft").unwrap();
        assert!(profile.rename_saved_deck(1, "  ").is_err());
        assert!(profile.rename_saved_deck(0, "draft").is_err());

        let mut loaded = PlayerProfile::load_at(&db, path.clone(), 5);
        assert_eq!(loaded.saved_decks, profile.saved_decks);
        loaded.load_saved_deck(&db, 0).unwrap();
        assert_eq!(loaded.active_deck, original);
        loaded.load_saved_deck(&db, 1).unwrap();
        assert_eq!(loaded.active_deck.len(), 39);
        assert!(loaded.deck_status(&db).is_err());
        loaded.delete_saved_deck(1).unwrap();
        assert!(loaded.delete_saved_deck(1).is_err());
        let loaded = PlayerProfile::load_at(&db, path.clone(), 6);
        assert_eq!(loaded.saved_decks.len(), 1);
        assert_eq!(loaded.saved_decks[0].cards, original);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn failed_save_or_traded_card_does_not_replace_active_or_saved_lists() {
        let db = database();
        let mut profile = PlayerProfile::new_fresh_install(&db, 8);
        profile.save_deck_copy("").unwrap();
        let saved = profile.saved_decks.clone();
        profile.active_deck.clear();
        let sold = profile.collection.owned[0].clone();
        profile.collection.remove_for_trade(&sold.serial).unwrap();
        assert!(profile.load_saved_deck(&db, 0).unwrap_err().contains("own"));
        assert!(profile.active_deck.is_empty());
        profile.save_warning = Some("Saving disabled".into());
        assert!(profile.rename_saved_deck(0, "New").is_err());
        assert!(profile.delete_saved_deck(0).is_err());
        assert_eq!(profile.saved_decks, saved);
    }

    #[test]
    fn auto_fill_recovers_each_starter_without_minting_cards() {
        let db = database();
        for seed in 0..25 {
            let mut profile = PlayerProfile::new_fresh_install(&db, seed);
            let owned = profile.collection.clone();
            profile.active_deck.clear();
            profile
                .auto_fill_deck(&db, &[], &HashSet::new(), DEFAULT_DECK_TARGETS)
                .unwrap();
            profile.deck_status(&db).unwrap();
            assert_eq!(profile.collection, owned);
            let lands: Vec<_> = profile
                .active_deck
                .iter()
                .filter_map(|id| db.get(id))
                .filter(|c| c.is_basic_land())
                .collect();
            assert_eq!(lands.len(), 17);
            let colors: HashSet<_> = lands.iter().map(|land| land.factions[0]).collect();
            let colors: Vec<_> = colors.into_iter().collect();
            assert!((1..=2).contains(&colors.len()));
            for id in &profile.active_deck {
                assert!(is_castable_in_factions(db.get(id).unwrap(), &colors));
            }
        }
    }

    #[test]
    fn auto_fill_honors_preferences_and_locks_and_rejects_impossible_requests() {
        let db = database();
        let mut profile = PlayerProfile::new_fresh_install(&db, 44);
        let factions = [Faction::Frost, Faction::Ember];
        for card in db
            .all()
            .iter()
            .filter(|c| c.card_type != CardType::Land && factions.iter().any(|&f| c.is_faction(f)))
        {
            profile
                .collection
                .mint_card(&db, BASE_SET_ID, &card.id)
                .unwrap();
        }
        let lock = db
            .all()
            .iter()
            .find(|card| {
                card.is_faction(Faction::Frost)
                    && card.card_type == CardType::Soldier
                    && is_castable_in_factions(card, &[Faction::Frost])
                    && !card.cost.pips.is_empty()
            })
            .unwrap();
        profile
            .collection
            .mint_card(&db, BASE_SET_ID, &lock.id)
            .unwrap();
        let ember = db.basic_land_for(Faction::Ember).unwrap();
        profile.active_deck = vec![lock.id.clone(), lock.id.clone(), ember.id.clone()];
        let locked: HashSet<_> = profile.active_deck.iter().cloned().collect();
        for targets in [DEFAULT_DECK_TARGETS, [18, 12, 6, 4]] {
            profile
                .auto_fill_deck(&db, &factions, &locked, targets)
                .unwrap();
            profile.deck_status(&db).unwrap();
            assert!(profile.deck_count(&lock.id) >= 2);
            assert!(profile.deck_count(&ember.id) >= 1);
            let mut counts = [0; 4];
            for id in &profile.active_deck {
                let card = db.get(id).unwrap();
                assert!(is_castable_in_factions(card, &factions));
                counts[kind(card)] += 1;
            }
            assert_eq!(counts, targets);
        }
        let before = profile.active_deck.clone();
        assert!(profile
            .auto_fill_deck(&db, &[Faction::Ember], &locked, DEFAULT_DECK_TARGETS)
            .is_err());
        assert!(profile
            .auto_fill_deck(&db, &factions, &locked, [14, 15, 5, 3])
            .is_err());
        assert_eq!(profile.active_deck, before);
    }

    #[test]
    fn basic_lands_follow_pip_demand_and_preserve_existing_lands() {
        let db = database();
        let colors = [Faction::Frost, Faction::Ember];
        let [frost, ember] = colors.map(|f| {
            db.all()
                .iter()
                .find(|c| {
                    c.cost.pips.len() == 1
                        && c.cost.pips[0].satisfied_by(f.essence_type())
                        && c.factions == [f]
                })
                .unwrap()
        });
        let mut chosen = vec![frost; 15];
        chosen.extend([ember; 5]);
        chosen.push(db.basic_land_for(Faction::Ember).unwrap());
        fill_lands(&db, &mut chosen, &colors).unwrap();
        assert_eq!(chosen.len(), DECK_SIZE);
        let lands = |f| {
            chosen
                .iter()
                .filter(|c| c.is_basic_land() && c.is_faction(f))
                .count()
        };
        assert_eq!(lands(Faction::Frost), 15);
        assert_eq!(lands(Faction::Ember), 5);
    }
}
