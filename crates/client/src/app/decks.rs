//! Deck editing and collection controls shared by pointer and focus navigation.
use super::*;
use crate::profile::DEFAULT_DECK_TARGETS;
use crate::screens::{DeckPanel, DeckPrompt};
use bevy::input::keyboard::Key;
use fcg_core::card::{CardDef, Keyword, Rarity};
use fcg_core::deck::DECK_SIZE;

mod view;

#[derive(Clone, Debug)]
pub(super) enum DeckAction {
    Show(DeckPanel),
    Confirm(DeckPrompt),
    Copy,
    Create,
    Empty,
    ToggleFilters,
    Swap(String),
    Replace(String),
    ToggleLock(String),
    LockCurrent,
    ClearLocks,
    ChooseFaction(Faction),
    Adjust(usize, isize),
    Reset,
    Character(char),
    Erase,
    Clear,
    ApplyName,
    CycleFilter(usize),
    ResetFilters,
}

pub(super) fn preferred(app: &GameAppState, action: &UiAction) -> bool {
    use DeckAction as D;
    match app.collection_ui.panel {
        DeckPanel::Collection => matches!(action, UiAction::Deck(D::Show(DeckPanel::New))),
        DeckPanel::Build => matches!(action, UiAction::Deck(D::Confirm(DeckPrompt::Fill))),
        DeckPanel::New => matches!(action, UiAction::Deck(D::Create)),
        DeckPanel::Swap => matches!(action, UiAction::Deck(D::Replace(_))),
        DeckPanel::Saved => matches!(action, UiAction::Deck(D::Confirm(DeckPrompt::Load(_)))),
        DeckPanel::Rename(_) | DeckPanel::Search => matches!(action, UiAction::Deck(D::ApplyName)),
    }
}

pub(super) fn focus_card(app: &mut GameAppState, action: &UiAction) {
    if app.screen != AppScreen::CollectionDeckBuilder
        || app.collection_ui.panel != DeckPanel::Collection
    {
        return;
    }
    if let UiAction::SelectCard(id) = action {
        if app.collection_ui.selected_card_id != *id {
            app.collection_ui.selected_card_id.clone_from(id);
            app.collection_ui.status_message.clear();
            app.dirty = true;
        }
    }
}

/// Unavailable actions still explain the specific ownership or copy limit
/// when activated. The tile, detail button and gamepad legend agree on it.
fn add_action(app: &GameAppState, id: &str) -> (&'static str, UiAction, bool) {
    let full = app.profile.active_deck.len() >= DECK_SIZE;
    let action = if full {
        UiAction::Deck(DeckAction::Swap(id.to_owned()))
    } else {
        UiAction::AddCardToDeck(id.to_owned())
    };
    if app.profile.check_incoming(&app.db, id).is_err() {
        let owned = app.profile.collection.owned_count(id);
        return (
            if owned == 0 { "Unowned" } else { "At limit" },
            action,
            false,
        );
    }
    (if full { "Swap" } else { "Add" }, action, true)
}

/// The same mapping drives shortcut dispatch and the live controller legend.
fn binding(
    app: &GameAppState,
    input: SemanticUiAction,
    focused: Option<&UiAction>,
) -> Option<(&'static str, UiAction)> {
    use DeckAction as D;
    use DeckPanel as P;
    use SemanticUiAction as S;
    use UiAction as U;
    if app.screen != AppScreen::CollectionDeckBuilder || app.nav.inspecting || app.tutorial_open {
        return None;
    }
    Some(match (app.collection_ui.panel, input) {
        (P::Collection, S::CycleZonePrev) => ("Prev page", U::CollectionPage(-1)),
        (P::Collection, S::CycleZoneNext) => ("Next page", U::CollectionPage(1)),
        (P::Collection, S::ToggleFullControl) => (
            if app.collection_ui.deck_only {
                "Collection"
            } else {
                "My deck"
            },
            U::ToggleDeckOnly,
        ),
        (P::Collection, S::Select | S::Confirm) => {
            let U::SelectCard(id) = focused? else {
                return None;
            };
            let (title, action, _) = add_action(app, id);
            (title, action)
        }
        (P::Collection, S::PassPriority) => {
            let id = navigation::card_for(app, focused?)?;
            if app.profile.deck_count(&id) == 0 {
                return None;
            }
            ("Remove", U::RemoveCardFromDeck(id))
        }
        (P::Collection | P::Saved | P::Build, S::OpenMenu) => ("Save copy", U::Deck(D::Copy)),
        (P::Build, S::PassPriority) => (
            if app.collection_ui.confirmation == Some(DeckPrompt::Fill) {
                "Confirm"
            } else {
                "Fill"
            },
            U::Deck(D::Confirm(DeckPrompt::Fill)),
        ),
        (P::New, S::PassPriority) => ("Build", U::Deck(D::Create)),
        (P::Rename(_) | P::Search, S::PassPriority) => ("Erase", U::Deck(D::Erase)),
        (P::Search, S::OpenMenu) => ("Search", U::Deck(D::ApplyName)),
        (P::Rename(_), S::OpenMenu) => ("Save", U::Deck(D::ApplyName)),
        _ => return None,
    })
}

pub(super) fn shortcut_label(
    app: &GameAppState,
    input: SemanticUiAction,
    focused: Option<&UiAction>,
) -> Option<&'static str> {
    binding(app, input, focused).map(|(title, _)| title)
}

pub(super) fn shortcut(
    app: &GameAppState,
    input: SemanticUiAction,
    focused: Option<&UiAction>,
) -> Option<UiAction> {
    if app.input_router.mode != InputMode::Gamepad {
        return None;
    }
    binding(app, input, focused).map(|(_, action)| action)
}

pub(super) fn editing_name(app: &GameAppState) -> bool {
    app.screen == AppScreen::CollectionDeckBuilder
        && matches!(
            app.collection_ui.panel,
            DeckPanel::Rename(_) | DeckPanel::Search
        )
        && !app.tutorial_open
}

pub(super) fn type_name(app: &mut GameAppState, event: &KeyboardInput) {
    if !event.state.is_pressed() {
        return;
    }
    let name = &mut app.collection_ui.deck_name;
    match &event.logical_key {
        Key::Character(text) => name.extend(text.chars().filter(|c| !c.is_control())),
        Key::Space => name.push(' '),
        Key::Backspace => {
            name.pop();
        }
        _ => return,
    }
    app.nav.key = Some(format!("{:?}#0", UiAction::Deck(DeckAction::ApplyName)));
    app.dirty = true;
}

pub(super) fn back(app: &mut GameAppState) -> bool {
    if app.screen != AppScreen::CollectionDeckBuilder {
        return false;
    }
    let panel = match app.collection_ui.panel {
        DeckPanel::Rename(_) => DeckPanel::Saved,
        DeckPanel::Collection => return false,
        _ => DeckPanel::Collection,
    };
    handle(app, DeckAction::Show(panel));
    true
}

pub(super) fn handle(app: &mut GameAppState, action: DeckAction) {
    app.dirty = true;
    let old = app.collection_ui.panel;
    if let Err(message) = apply(app, action) {
        app.collection_ui.status_message = message;
    }
    if old != app.collection_ui.panel {
        app.nav.key = None;
        navigation::scroll_by(app, -f32::MAX);
        app.nav.follow = true;
    }
}

fn apply(app: &mut GameAppState, action: DeckAction) -> Result<(), String> {
    use DeckAction as D;
    use DeckPrompt as P;
    let ui = &mut app.collection_ui;
    let profile = &mut app.profile;
    let previous = ui.confirmation.take();
    ui.status_message.clear();
    match action {
        D::Show(panel) => {
            if panel == DeckPanel::New {
                ui.auto_factions.clear();
                ui.targets = DEFAULT_DECK_TARGETS;
            } else if panel == DeckPanel::Search {
                ui.deck_name.clone_from(&ui.query);
            }
            if let DeckPanel::Rename(i) = panel {
                ui.deck_name = profile
                    .saved_decks
                    .get(i)
                    .ok_or("Unknown deck.")?
                    .name
                    .clone();
            }
            ui.panel = panel;
        }
        D::ToggleFilters => ui.show_filters = !ui.show_filters,
        D::Swap(id) => {
            profile.check_incoming(&app.db, &id)?;
            ui.swap_in = id;
            ui.panel = DeckPanel::Swap;
        }
        D::Replace(old) => {
            if ui.panel != DeckPanel::Swap {
                return Err("Choose a new card first.".into());
            }
            profile.swap_deck_card(&app.db, &old, &ui.swap_in)?;
            app.pending_sfx.push("card_move".into());
            if profile.deck_count(&old) == 0 {
                ui.locked_ids.remove(&old);
            }
            ui.status_message = format!(
                "Swapped {} for {}.",
                app.db.get(&old).map_or(old.as_str(), |c| c.name.as_str()),
                app.db
                    .get(&ui.swap_in)
                    .map_or(ui.swap_in.as_str(), |c| c.name.as_str())
            );
            ui.selected_card_id = std::mem::take(&mut ui.swap_in);
            ui.panel = DeckPanel::Collection;
        }
        D::Create | D::Empty => {
            let cards = if matches!(action, D::Create) {
                profile.preview_fill(&app.db, &ui.auto_factions, &HashSet::new(), ui.targets)?
            } else {
                Vec::new()
            };
            let name = profile.create_deck(&app.db, cards)?;
            if name.is_some() {
                app.pending_sfx.push("shuffle".into());
            }
            ui.reset_filters();
            ui.show_filters = false;
            ui.locked_ids.clear();
            ui.panel = DeckPanel::Collection;
            ui.deck_only = name.is_some();
            ui.owned_only = name.is_none();
            ui.status_message = if let Some(saved) = name {
                format!("{saved} is ready. Rename it in Saved decks.")
            } else {
                if ui.auto_factions.len() == 1 {
                    ui.filter_faction = ui.auto_factions.first().copied();
                }
                "Choose cards from your collection. Your edits save automatically.".into()
            };
        }
        D::Copy => {
            profile.save_deck_copy("")?;
            ui.panel = DeckPanel::Saved;
            ui.status_message = format!(
                "Saved a copy as {}.",
                profile.saved_decks.last().unwrap().name
            );
        }
        D::Confirm(prompt) if previous != Some(prompt) => {
            ui.confirmation = Some(prompt);
            ui.status_message = match prompt {
                P::Delete(_) => "Choose Confirm delete to permanently remove this saved copy.",
                P::Fill => {
                    "Auto-fill replaces unlocked cards. Save a copy first to keep this list."
                }
                _ => "Loading replaces the active list. Save a copy first to keep your edits.",
            }
            .into();
        }
        D::Confirm(P::Delete(i)) => {
            profile.delete_saved_deck(i)?;
            ui.status_message = "Deleted the saved copy. Your active deck is unchanged.".into();
        }
        D::Confirm(prompt) => {
            match prompt {
                P::Load(i) => profile.load_saved_deck(&app.db, i)?,
                P::Starter(i) => profile.select_starter_deck(&app.db, i)?,
                P::Fill => profile.auto_fill_deck(
                    &app.db,
                    &ui.auto_factions,
                    &ui.locked_ids,
                    ui.targets,
                )?,
                P::Delete(_) => unreachable!(),
            }
            if prompt != P::Fill {
                ui.locked_ids.clear();
            }
            app.pending_sfx.push("shuffle".into());
            ui.panel = DeckPanel::Collection;
            ui.deck_only = true;
            ui.reset_filters();
            ui.selected_card_id = profile.active_deck.first().cloned().unwrap_or_default();
            ui.status_message = "Active deck updated.".into();
        }
        D::ToggleLock(id) => {
            if profile.deck_count(&id) == 0 {
                return Err("Add this card before locking it.".into());
            }
            if ui.locked_ids.remove(&id) {
                ui.status_message = "Unlocked this card for auto-fill.".into();
            } else {
                ui.locked_ids.insert(id);
                ui.status_message = "Auto-fill will keep every copy of this card.".into();
            }
        }
        D::LockCurrent => ui.locked_ids = profile.active_deck.iter().cloned().collect(),
        D::ClearLocks => ui.locked_ids.clear(),
        D::ChooseFaction(f) => {
            if ui.auto_factions.contains(&f) {
                ui.auto_factions.retain(|&color| color != f);
            } else if ui.auto_factions.len() < 2 {
                ui.auto_factions.push(f);
            } else {
                return Err("Deselect a faction before choosing another.".into());
            }
        }
        D::Adjust(index, delta) => {
            if let Some(count) = ui.targets.get_mut(index) {
                // Keep the total playable. Trade one slot with Soldiers, or
                // with Lands when editing the Soldier count.
                let before = *count;
                let next = before.saturating_add_signed(delta).min(DECK_SIZE);
                let other = [1, 0, 2, 3]
                    .into_iter()
                    .find(|&i| i != index && (next < before || ui.targets[i] >= next - before));
                if let Some(i) = other {
                    ui.targets[i] = ui.targets[i] + before - next;
                    ui.targets[index] = next;
                }
            }
        }
        D::Reset => {
            ui.targets = DEFAULT_DECK_TARGETS;
            ui.auto_factions.clear();
        }
        D::Character(c) => ui.deck_name.push(c),
        D::Erase => {
            ui.deck_name.pop();
        }
        D::Clear => ui.deck_name.clear(),
        D::ApplyName => {
            if let DeckPanel::Rename(i) = ui.panel {
                profile.rename_saved_deck(i, &ui.deck_name)?;
                ui.panel = DeckPanel::Saved;
                ui.status_message = "Saved the new name.".into();
            } else if ui.panel == DeckPanel::Search {
                ui.query = ui.deck_name.trim().to_owned();
                ui.panel = DeckPanel::Collection;
                ui.page = 0;
            }
        }
        D::CycleFilter(i) => {
            let lengths = [TYPES.len(), RARITIES.len(), 7, KEYWORDS.len(), THEMES.len()];
            if let Some(value) = ui.filters.get_mut(i) {
                *value = (*value + 1) % (lengths[i] + 1);
                ui.page = 0;
            }
        }
        D::ResetFilters => ui.reset_filters(),
    }
    Ok(())
}

impl CollectionScreenState {
    fn reset_filters(&mut self) {
        self.page = 0;
        self.filters = [0; 5];
        self.query.clear();
        self.owned_only = false;
        self.filter_faction = None;
    }
}

const THEMES: [&str; 2] = ["Faerie", "Crystal"];
const TYPES: [CardType; 4] = [
    CardType::Soldier,
    CardType::Spell,
    CardType::Relic,
    CardType::Land,
];
const RARITIES: [Rarity; 5] = [
    Rarity::Folk,
    Rarity::Choice,
    Rarity::Renowned,
    Rarity::Crown,
    Rarity::Basic,
];
const KEYWORDS: [Keyword; 12] = [
    Keyword::Skyborne,
    Keyword::Lookout,
    Keyword::Vanguard,
    Keyword::Twinblow,
    Keyword::Rush,
    Keyword::Siphon,
    Keyword::Overwhelm,
    Keyword::Duelist,
    Keyword::Nightveil,
    Keyword::Nimble,
    Keyword::Mend,
    Keyword::Bulwark,
];

fn matches_filters(card: &CardDef, filters: [usize; 5]) -> bool {
    let [kind, rarity, cost, keyword, theme] = filters;
    (kind == 0 || card.card_type == TYPES[kind - 1])
        && (rarity == 0 || card.rarity == RARITIES[rarity - 1])
        && (cost == 0 || card.cost.total(1).min(7) as usize == cost)
        && (keyword == 0 || card.has_keyword(KEYWORDS[keyword - 1]))
        && (theme == 0 || card.tags.iter().any(|tag| tag == THEMES[theme - 1]))
}

pub(super) fn build_collection_ui(
    root: &mut ChildBuilder,
    app: &mut GameAppState,
    asset_server: &AssetServer,
    images: &Assets<Image>,
) {
    view::build(root, app, asset_server, images);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::ButtonState;

    fn fixture() -> GameAppState {
        let mut state = GameAppState::new(DeviceFormFactor::DesktopWindow, 1280, 800);
        state.tutorial_open = false;
        state.screen = AppScreen::CollectionDeckBuilder;
        state
    }

    #[test]
    fn remove_shortcut_and_hint_require_focus_on_a_card_in_the_deck() {
        let mut app = fixture();
        app.input_router.mode = InputMode::Gamepad;
        let id = app.profile.active_deck[0].clone();
        app.collection_ui.selected_card_id.clone_from(&id);
        let input = SemanticUiAction::PassPriority;
        for action in [
            UiAction::Deck(DeckAction::Show(DeckPanel::New)),
            UiAction::Deck(DeckAction::ToggleFilters),
        ] {
            assert!(shortcut_label(&app, input, Some(&action)).is_none());
            assert!(shortcut(&app, input, Some(&action)).is_none());
        }
        let card = UiAction::SelectCard(id);
        assert_eq!(shortcut_label(&app, input, Some(&card)), Some("Remove"));
        app.profile.active_deck.clear();
        assert!(shortcut_label(&app, input, Some(&card)).is_none());
        assert!(shortcut(&app, input, Some(&card)).is_none());
    }

    #[test]
    fn controller_creates_edits_and_saves_without_keyboard_or_pointer() {
        use super::super::tests::{focus, harness, pad, st};
        use bevy::prelude::GamepadButton as B;
        let mut app = harness();
        pad(&mut app, B::West);
        assert_eq!(st(&mut app).screen, AppScreen::CollectionDeckBuilder);
        pad(&mut app, B::South);
        assert_eq!(st(&mut app).collection_ui.panel, DeckPanel::New);
        pad(&mut app, B::West);
        let snapshot = st(&mut app).profile.active_deck.clone();
        assert_eq!(snapshot.len(), DECK_SIZE);
        assert_eq!(st(&mut app).profile.saved_decks[0].cards, snapshot);
        let id = st(&mut app).collection_ui.selected_card_id.clone();
        focus(&mut app, UiAction::SelectCard(id.clone()), true);
        pad(&mut app, B::North);
        assert!(st(&mut app).nav.inspecting);
        pad(&mut app, B::East);
        pad(&mut app, B::West);
        assert_eq!(st(&mut app).profile.active_deck.len(), DECK_SIZE - 1);
        pad(&mut app, B::Select);
        assert!(!st(&mut app).collection_ui.deck_only);
        pad(&mut app, B::RightTrigger);
        assert_eq!(st(&mut app).collection_ui.page, 1);
        pad(&mut app, B::LeftTrigger);
        assert_eq!(st(&mut app).collection_ui.page, 0);
        focus(&mut app, UiAction::SelectCard(id), true);
        pad(&mut app, B::South);
        assert_eq!(st(&mut app).profile.active_deck.len(), DECK_SIZE);
        pad(&mut app, B::Start);
        assert_eq!(st(&mut app).collection_ui.panel, DeckPanel::Saved);
        assert_eq!(st(&mut app).profile.saved_decks.len(), 2);
    }

    #[test]
    fn starting_empty_preserves_the_draft_and_search_works_from_a_gamepad() {
        use DeckAction as D;
        let mut app = fixture();
        app.profile.active_deck.pop();
        let draft = app.profile.active_deck.clone();
        handle(&mut app, D::Show(DeckPanel::New));
        handle(&mut app, D::ChooseFaction(Faction::Ember));
        handle(&mut app, D::Empty);
        assert_eq!(app.profile.saved_decks[0].cards, draft);
        assert!(app.profile.active_deck.is_empty());
        assert!(app.collection_ui.owned_only);
        assert_eq!(app.collection_ui.filter_faction, Some(Faction::Ember));
        handle(&mut app, D::Show(DeckPanel::Search));
        for c in "ELF".chars() {
            handle(&mut app, D::Character(c));
        }
        handle(&mut app, D::ApplyName);
        assert_eq!(app.collection_ui.query, "ELF");
        handle(&mut app, D::ResetFilters);
        assert!(app.collection_ui.query.is_empty());
    }

    #[test]
    fn collection_filters_follow_database_tags_and_reset() {
        let mut app = fixture();
        for (i, tag) in THEMES.iter().enumerate() {
            handle(&mut app, DeckAction::CycleFilter(4));
            assert_eq!(app.collection_ui.filters[4], i + 1);
            for card in app.db.all() {
                assert_eq!(
                    matches_filters(card, app.collection_ui.filters),
                    card.tags.iter().any(|t| t == tag)
                );
            }
        }
        handle(&mut app, DeckAction::ResetFilters);
        assert!(app
            .db
            .all()
            .iter()
            .all(|card| matches_filters(card, app.collection_ui.filters)));
    }

    #[test]
    fn saved_deck_controls_require_confirmation_and_accept_both_name_inputs() {
        use DeckAction as D;
        let mut app = fixture();
        let original = app.profile.active_deck.clone();
        handle(&mut app, D::Copy);
        assert_eq!(app.collection_ui.panel, DeckPanel::Saved);
        handle(&mut app, D::Show(DeckPanel::Rename(0)));
        assert!(editing_name(&app));
        handle(&mut app, D::Clear);
        handle(&mut app, D::Character('A'));
        type_name(
            &mut app,
            &KeyboardInput {
                key_code: KeyCode::KeyX,
                logical_key: Key::Character("x".into()),
                repeat: false,
                state: ButtonState::Pressed,
                window: Entity::PLACEHOLDER,
            },
        );
        handle(&mut app, D::ApplyName);
        assert_eq!(app.profile.saved_decks[0].name, "Ax");
        app.profile.active_deck.clear();
        handle(&mut app, D::Confirm(DeckPrompt::Load(0)));
        assert!(app.profile.active_deck.is_empty());
        handle(&mut app, D::Confirm(DeckPrompt::Load(0)));
        assert_eq!(app.profile.active_deck, original);

        handle(&mut app, D::Show(DeckPanel::Saved));
        handle(&mut app, D::Confirm(DeckPrompt::Delete(0)));
        assert!(back(&mut app));
        assert_eq!(app.collection_ui.panel, DeckPanel::Collection);
        handle(&mut app, D::Show(DeckPanel::Saved));
        handle(&mut app, D::Confirm(DeckPrompt::Delete(0)));
        assert_eq!(app.profile.saved_decks.len(), 1);
        handle(&mut app, D::Confirm(DeckPrompt::Delete(0)));
        assert!(app.profile.saved_decks.is_empty());
        assert_eq!(app.profile.active_deck, original);
    }

    #[test]
    fn auto_fill_controls_keep_locks_and_clear_filters_after_success() {
        use DeckAction as D;
        let mut app = fixture();
        let id = app.profile.collection.owned[0].card_id.clone();
        app.profile.active_deck = vec![id.clone()];
        handle(&mut app, D::ToggleLock(id.clone()));
        handle(&mut app, D::CycleFilter(1));
        handle(&mut app, D::Show(DeckPanel::Build));
        handle(&mut app, D::ChooseFaction(Faction::Ember));
        handle(&mut app, D::ChooseFaction(Faction::Frost));
        handle(&mut app, D::ChooseFaction(Faction::Dawn));
        assert_eq!(app.collection_ui.auto_factions.len(), 2);
        handle(&mut app, D::Adjust(0, 1));
        assert_eq!(app.collection_ui.targets[0], 18);
        handle(&mut app, D::Reset);
        assert!(app.collection_ui.auto_factions.is_empty());
        handle(&mut app, D::Confirm(DeckPrompt::Fill));
        assert_eq!(app.profile.active_deck.len(), 1);
        handle(&mut app, D::Confirm(DeckPrompt::Fill));
        assert!(app.profile.deck_status(&app.db).is_ok());
        assert!(app.profile.active_deck.contains(&id));
        assert!(app.collection_ui.locked_ids.contains(&id));
        assert_eq!(app.collection_ui.filters, [0; 5]);
        assert!(app.collection_ui.deck_only);
    }

    #[test]
    fn collection_controls_render_and_drive_the_saved_list_without_a_window() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<theater::Art>()
            .add_event::<AppExit>()
            .insert_resource(fixture())
            .add_systems(
                Update,
                (handle_ui_button_clicks, rebuild_ui_when_dirty).chain(),
            );
        app.update();
        let activate = |app: &mut App, action: DeckAction| {
            let world = app.world_mut();
            let key = format!("{:?}", UiAction::Deck(action));
            let entity = world
                .query::<(Entity, &UiAction)>()
                .iter(world)
                .find(|(_, a)| format!("{a:?}") == key)
                .unwrap_or_else(|| panic!("Missing {key}"))
                .0;
            world.entity_mut(entity).insert(Interaction::Pressed);
            app.update();
        };
        activate(&mut app, DeckAction::Copy);
        activate(&mut app, DeckAction::Show(DeckPanel::Rename(0)));
        activate(&mut app, DeckAction::Clear);
        activate(&mut app, DeckAction::Character('K'));
        activate(&mut app, DeckAction::ApplyName);
        assert_eq!(
            app.world().resource::<GameAppState>().profile.saved_decks[0].name,
            "K"
        );
        activate(&mut app, DeckAction::Show(DeckPanel::Build));
        activate(&mut app, DeckAction::LockCurrent);
        activate(&mut app, DeckAction::Confirm(DeckPrompt::Fill));
        activate(&mut app, DeckAction::Confirm(DeckPrompt::Fill));
        assert_eq!(
            app.world().resource::<GameAppState>().collection_ui.panel,
            DeckPanel::Collection
        );
    }
}
