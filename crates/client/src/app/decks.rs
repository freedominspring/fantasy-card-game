//! Deck editing and collection controls shared by pointer and focus navigation.
use super::*;
use crate::profile::DEFAULT_DECK_TARGETS;
use crate::screens::{DeckPanel, DeckPrompt};
use bevy::input::keyboard::Key;
use fcg_core::card::{CardDef, Keyword, Rarity};
use fcg_core::deck::DECK_SIZE;

#[derive(Clone, Debug)]
pub(super) enum DeckAction {
    Show(DeckPanel),
    Confirm(DeckPrompt),
    Copy,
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

pub(super) fn editing_name(app: &GameAppState) -> bool {
    app.screen == AppScreen::CollectionDeckBuilder
        && matches!(app.collection_ui.panel, DeckPanel::Rename(_))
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
        app.nav.follow = true;
        navigation::scroll_by(app, -f32::MAX);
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
                *count = count.saturating_add_signed(delta).min(DECK_SIZE);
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

fn row(parent: &mut ChildBuilder, f: impl FnOnce(&mut ChildBuilder)) {
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            flex_wrap: FlexWrap::Wrap,
            flex_shrink: 0.,
            ..default()
        })
        .with_children(f);
}

fn label(parent: &mut ChildBuilder, value: impl Into<String>) {
    parent.spawn((
        Text::new(value.into()),
        TextFont {
            font_size: 16.,
            ..default()
        },
        TextColor(Color::srgb(0.91, 0.93, 0.97)),
    ));
}

fn button(parent: &mut ChildBuilder, title: &str, action: DeckAction, active: bool) {
    let bg = match action {
        DeckAction::Confirm(DeckPrompt::Delete(_)) => Color::srgb(0.52, 0.18, 0.19),
        DeckAction::Confirm(_) | DeckAction::Copy | DeckAction::ApplyName => {
            Color::srgb(0.15, 0.40, 0.28)
        }
        _ => Color::srgb(0.19, 0.30, 0.45),
    };
    spawn_btn(parent, title, UiAction::Deck(action), bg, active);
}

fn confirmation(
    parent: &mut ChildBuilder,
    ui: &CollectionScreenState,
    title: &str,
    prompt: DeckPrompt,
) {
    let confirm = ui.confirmation == Some(prompt);
    let name = if confirm {
        match prompt {
            DeckPrompt::Delete(_) => "Confirm delete",
            DeckPrompt::Fill => "Confirm auto-fill",
            _ => "Confirm replacement",
        }
    } else {
        title
    };
    button(parent, name, DeckAction::Confirm(prompt), confirm);
}

fn build_saved(col: &mut ChildBuilder, app: &GameAppState) {
    let ui = &app.collection_ui;
    label(col, "Starter decks");
    row(col, |r| {
        for i in 0..app.profile.starter_decks.len() {
            confirmation(
                r,
                ui,
                &format!("Load starter {}", i + 1),
                DeckPrompt::Starter(i),
            );
        }
    });
    label(col, "Saved copies");
    if app.profile.saved_decks.is_empty() {
        label(
            col,
            "Choose Save a copy to keep your current list here. You can save unfinished decks.",
        );
    }
    for (i, saved) in app.profile.saved_decks.iter().enumerate() {
        row(col, |r| {
            label(
                r,
                format!("{}   |   {} / 40 cards", saved.name, saved.cards.len()),
            );
            confirmation(r, ui, "Load", DeckPrompt::Load(i));
            button(r, "Rename", DeckAction::Show(DeckPanel::Rename(i)), false);
            confirmation(r, ui, "Delete", DeckPrompt::Delete(i));
        });
    }
}

fn build_name(col: &mut ChildBuilder, ui: &CollectionScreenState) {
    label(col, format!("Deck name    {}_", ui.deck_name));
    label(col, "Type on a keyboard or choose letters below.");
    row(col, |r| {
        button(r, "Save name", DeckAction::ApplyName, false);
        button(r, "Cancel", DeckAction::Show(DeckPanel::Saved), false);
        button(r, "Clear", DeckAction::Clear, false);
        button(r, "Backspace", DeckAction::Erase, false);
        button(r, "Space", DeckAction::Character(' '), false);
    });
    for keys in ["1234567890", "QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM-"] {
        row(col, |r| {
            for ch in keys.chars() {
                button(r, &ch.to_string(), DeckAction::Character(ch), false);
            }
        });
    }
}

fn build_fill(col: &mut ChildBuilder, app: &GameAppState) {
    let ui = &app.collection_ui;
    let locked = app
        .profile
        .active_deck
        .iter()
        .filter(|id| ui.locked_ids.contains(*id))
        .count();
    label(
        col,
        format!(
            "Keeping {locked} locked cards. Lock a card in the active deck to keep all its copies."
        ),
    );
    row(col, |r| {
        button(r, "Keep current cards", DeckAction::LockCurrent, false);
        button(r, "Unlock all", DeckAction::ClearLocks, false);
        button(r, "Reset preferences", DeckAction::Reset, false);
    });
    label(
        col,
        "Choose one or two factions. Leave all unselected to use the best fit for your collection.",
    );
    row(col, |r| {
        for faction in Faction::FIVE {
            spawn_btn(
                r,
                &format!("{faction:?}"),
                UiAction::Deck(DeckAction::ChooseFaction(faction)),
                faction_color(Some(faction)),
                ui.auto_factions.contains(&faction),
            );
        }
    });
    let total = ui.targets.iter().sum::<usize>();
    label(col,format!("Preferred mix    {total} / 40 cards. Missing card types may be replaced by other owned cards."));
    row(col, |r| {
        for (index, title) in ["Lands", "Soldiers", "Spells", "Relics"].iter().enumerate() {
            row(r, |controls| {
                button(controls, "-", DeckAction::Adjust(index, -1), false);
                label(controls, format!("{title}  {}", ui.targets[index]));
                button(controls, "+", DeckAction::Adjust(index, 1), false);
            });
        }
    });
    row(col, |r| confirmation(r, ui, "Fill deck", DeckPrompt::Fill));
}

fn filters(col: &mut ChildBuilder, ui: &CollectionScreenState) {
    let [kind, rarity, cost, keyword, theme] = ui.filters;
    let labels = [
        if kind == 0 {
            "Any type".into()
        } else {
            format!("{:?}", TYPES[kind - 1])
        },
        if rarity == 0 {
            "Any rarity".into()
        } else {
            format!("{:?}", RARITIES[rarity - 1])
        },
        match cost {
            0 => "Any cost".into(),
            7 => "Cost 7+".into(),
            _ => format!("Cost {cost}"),
        },
        if keyword == 0 {
            "Any keyword".into()
        } else {
            format!("{:?}", KEYWORDS[keyword - 1])
        },
        if theme == 0 {
            "Any theme".to_owned()
        } else {
            THEMES[theme - 1].to_owned()
        },
    ];
    row(col, |r| {
        for (i, title) in labels.iter().enumerate() {
            button(r, title, DeckAction::CycleFilter(i), ui.filters[i] > 0);
        }
        button(r, "Clear filters", DeckAction::ResetFilters, false);
    })
}

pub(super) fn deck_controls(col: &mut ChildBuilder, app: &GameAppState) {
    let mut curve = [0; 7];
    let mut kinds = std::collections::BTreeMap::new();
    for card in app
        .profile
        .active_deck
        .iter()
        .filter_map(|id| app.db.get(id))
    {
        *kinds.entry(card.card_type).or_insert(0) += 1;
        if card.card_type != CardType::Land {
            curve[card.cost.total(1).clamp(1, 7) as usize - 1] += 1;
        }
    }
    let count = |ty| kinds.get(&ty).copied().unwrap_or(0);
    col.spawn((
        Text::new(format!(
            "Lands {}   Soldiers {}   Spells {}   Relics {}    |    Cost 1 to 7+   {}",
            count(CardType::Land),
            count(CardType::Soldier),
            count(CardType::Spell),
            count(CardType::Relic),
            curve.map(|n| n.to_string()).join(" / ")
        )),
        TextFont {
            font_size: 16.,
            ..default()
        },
    ));

    let ui = &app.collection_ui;
    if !ui.status_message.is_empty() {
        col.spawn((
            Text::new(&ui.status_message),
            TextFont {
                font_size: 16.,
                ..default()
            },
            TextColor(Color::srgb(0.97, 0.82, 0.54)),
        ));
    }
    if matches!(ui.panel, DeckPanel::Rename(_)) {
        return;
    }
    row(col, |r| {
        let browse = ui.panel == DeckPanel::Collection;
        if browse {
            spawn_btn(
                r,
                if ui.deck_only {
                    "Show collection"
                } else {
                    "Show active deck"
                },
                UiAction::ToggleDeckOnly,
                Color::srgb(0.19, 0.30, 0.45),
                ui.deck_only,
            );
        } else {
            button(
                r,
                "Back to cards",
                DeckAction::Show(DeckPanel::Collection),
                false,
            );
        }
        button(
            r,
            "Auto-fill",
            DeckAction::Show(DeckPanel::Build),
            ui.panel == DeckPanel::Build,
        );
        button(
            r,
            "Saved decks",
            DeckAction::Show(DeckPanel::Saved),
            ui.panel == DeckPanel::Saved,
        );
        button(r, "Save a copy", DeckAction::Copy, false);
        spawn_btn(
            r,
            "Test vs AI",
            UiAction::StartMatch(Difficulty::Easy),
            Color::srgb(0.27, 0.26, 0.43),
            false,
        );
        if browse {
            spawn_btn(
                r,
                "Main menu",
                UiAction::BackToMenu,
                Color::srgb(0.22, 0.24, 0.31),
                false,
            );
        }
    });
}

pub(super) fn build_collection_ui(
    root: &mut ChildBuilder,
    app: &mut GameAppState,
    asset_server: &AssetServer,
    images: &Assets<Image>,
) {
    let deck_ok = app.profile.deck_status(&app.db);
    let deck_banner = match &deck_ok {
        Ok(()) => format!(
            "Active Deck: {} cards [LEGAL]",
            app.profile.active_deck.len()
        ),
        Err(e) => format!(
            "Active Deck: {} cards [{}]",
            app.profile.active_deck.len(),
            e
        ),
    };

    let mut owned_counts = HashMap::new();
    for inst in &app.profile.collection.owned {
        *owned_counts.entry(inst.card_id.clone()).or_insert(0usize) += 1;
    }
    // Filter cards
    let filter_f = app.collection_ui.filter_faction;
    let owned_only = app.collection_ui.owned_only;
    let mut matching_ids: Vec<String> = app
        .db
        .all()
        .iter()
        .filter(|c| {
            let f_ok = filter_f.is_none_or(|f| c.factions.contains(&f));
            let o_ok = !owned_only || c.supply_cap.is_none() || owned_counts.contains_key(&c.id);
            f_ok && o_ok
                && matches_filters(c, app.collection_ui.filters)
                && (!app.collection_ui.deck_only || app.profile.deck_count(&c.id) > 0)
        })
        .map(|c| c.id.clone())
        .collect();
    matching_ids.sort();

    let per_page = if app.viewport.0 < 700.0 {
        6usize
    } else {
        12usize
    };
    let max_page = matching_ids.len().saturating_sub(1) / per_page;
    if app.collection_ui.page > max_page {
        app.collection_ui.page = max_page;
    }
    let start = app.collection_ui.page * per_page;
    let page_ids: Vec<String> = matching_ids
        .iter()
        .skip(start)
        .take(per_page)
        .cloned()
        .collect();
    if !page_ids.contains(&app.collection_ui.selected_card_id) {
        app.collection_ui.selected_card_id = page_ids.first().cloned().unwrap_or_default();
    }
    let selected_id = app.collection_ui.selected_card_id.clone();

    // Preload card art handles
    let mut art_map: HashMap<String, Handle<Image>> = HashMap::new();
    if app.collection_ui.panel == DeckPanel::Collection {
        for id in &page_ids {
            if let Some(h) = try_load_card_art(app, asset_server, images, id) {
                art_map.insert(id.clone(), h);
            }
        }
    }

    root.spawn(Node {
        flex_shrink: 0.,
        width: Val::Percent(100.),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(6.0),
        ..default()
    })
    .with_children(|col| {
        col.spawn((
            Text::new(format!(
                "COLLECTION & DECK BUILDER  |  {}  |  Page {}/{}",
                deck_banner,
                app.collection_ui.page + 1,
                max_page + 1
            )),
            TextFont {
                font_size: 18.0,
                ..default()
            },
            TextColor(Color::srgb(0.96, 0.86, 0.52)),
        ));

        deck_controls(col, app);
        match app.collection_ui.panel {
            DeckPanel::Saved => return build_saved(col, app),
            DeckPanel::Build => return build_fill(col, app),
            DeckPanel::Rename(_) => return build_name(col, &app.collection_ui),
            DeckPanel::Collection => {}
        }
        filters(col, &app.collection_ui);
        if matching_ids.is_empty() {
            label(col, "No cards match these filters.");
        }
        // Filter bar
        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|row| {
            spawn_btn(
                row,
                "All",
                UiAction::FilterFaction(None),
                Color::srgb(0.28, 0.30, 0.38),
                filter_f.is_none(),
            );
            for f in [
                Faction::Verdant,
                Faction::Frost,
                Faction::Shadow,
                Faction::Ember,
                Faction::Dawn,
                Faction::Colorless,
            ] {
                spawn_btn(
                    row,
                    &format!("{:?}", f),
                    UiAction::FilterFaction(Some(f)),
                    faction_color(Some(f)),
                    filter_f == Some(f),
                );
            }
            spawn_btn(
                row,
                if owned_only {
                    "Owned: YES"
                } else {
                    "Owned: ALL"
                },
                UiAction::ToggleOwnedOnly,
                Color::srgb(0.32, 0.36, 0.44),
                owned_only,
            );
            spawn_btn(
                row,
                "< Prev",
                UiAction::CollectionPage(-1),
                Color::srgb(0.24, 0.26, 0.32),
                false,
            );
            spawn_btn(
                row,
                "Next >",
                UiAction::CollectionPage(1),
                Color::srgb(0.24, 0.26, 0.32),
                false,
            );
        });

        // Selected card inspector + Add/Remove Deck controls
        if let Some(card) = app.db.get(&selected_id) {
            let supply = app.profile.format_supply_badge(card);
            col.spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                padding: UiRect::all(Val::Px(8.0)),
                ..default()
            })
            .with_children(|insp| {
                insp.spawn((
                    Text::new(format!(
                        "Selected: #{} {} ({:?}, Cost {}) | {}{}",
                        card.id,
                        card.name,
                        card.card_type,
                        card.cost.total(0),
                        supply,
                        if card.rules_text.is_empty() {
                            String::new()
                        } else {
                            format!(" | {}", card.rules_text)
                        }
                    )),
                    TextFont {
                        font_size: 13.0,
                        ..default()
                    },
                    TextColor(Color::WHITE),
                ));
                spawn_btn(
                    insp,
                    "Inspect",
                    UiAction::InspectCard(selected_id.clone()),
                    Color::srgb(0.19, 0.30, 0.45),
                    false,
                );
                if app.profile.deck_count(&selected_id) > 0 {
                    let locked = app.collection_ui.locked_ids.contains(&selected_id);
                    button(
                        insp,
                        if locked {
                            "Unlock copies"
                        } else {
                            "Lock copies"
                        },
                        DeckAction::ToggleLock(selected_id.clone()),
                        locked,
                    );
                }
                spawn_btn(
                    insp,
                    "+ Add to Deck",
                    UiAction::AddCardToDeck(selected_id.clone()),
                    Color::srgb(0.20, 0.48, 0.28),
                    false,
                );
                spawn_btn(
                    insp,
                    "- Remove",
                    UiAction::RemoveCardFromDeck(selected_id.clone()),
                    Color::srgb(0.50, 0.22, 0.22),
                    false,
                );
            });
        }
        // Use even rows of cards with the same gutters as the surrounding controls.
        let pad = (app.viewport.0 * app.layout.safe_margin_ratio).max(12.);
        let available = app.viewport.0 - 2. * pad;
        let columns = if available >= 1020. {
            6.
        } else if available >= 660. {
            4.
        } else {
            2.
        };
        let tile_width = (available / columns).floor() - 6.;
        let art_width = (tile_width - 20.).clamp(60., 100.);
        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|grid| {
            for id in &page_ids {
                if let Some(card) = app.db.get(id) {
                    let owned = if card.supply_cap.is_none() {
                        "Unlimited".to_string()
                    } else {
                        owned_counts
                            .get(id)
                            .copied()
                            .unwrap_or_default()
                            .to_string()
                    };
                    let in_deck = app.profile.deck_count(id);
                    let supply = app.profile.format_supply_badge(card);
                    let is_sel = *id == selected_id;
                    let bg = faction_color(card.factions.first().copied());

                    grid.spawn((
                        Button,
                        UiAction::SelectCard(id.clone()),
                        Node {
                            width: Val::Px(tile_width),
                            padding: UiRect::all(Val::Px(6.0)),
                            margin: UiRect::all(Val::Px(3.0)),
                            border: UiRect::all(Val::Px(if is_sel { 3.0 } else { 1.0 })),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(3.0),
                            ..default()
                        },
                        BackgroundColor(bg),
                        BorderColor(if is_sel {
                            Color::srgb(1.0, 0.85, 0.35)
                        } else {
                            Color::srgb(0.55, 0.58, 0.65)
                        }),
                    ))
                    .with_children(|tile| {
                        // Keep hit targets still while a new page's WebP files decode.
                        let slot = Node {
                            align_self: AlignSelf::Center,
                            width: Val::Px(art_width),
                            height: Val::Px(art_width * 1.4),
                            ..default()
                        };
                        if let Some(h) = art_map.get(id) {
                            tile.spawn((ImageNode::new(h.clone()), slot));
                        } else if app.art_handles.contains_key(id) {
                            tile.spawn((slot, BackgroundColor(Color::srgba(0., 0., 0., 0.24))));
                        }
                        tile.spawn((
                            Text::new(format!(
                                "{}#{} {}",
                                if app.collection_ui.locked_ids.contains(id) {
                                    "[Locked] "
                                } else {
                                    ""
                                },
                                card.id,
                                card.name
                            )),
                            TextFont {
                                font_size: 13.0,
                                ..default()
                            },
                            TextColor(Color::WHITE),
                        ));
                        tile.spawn((
                            Text::new(format!("{} | Owned: {} | Deck: {}", supply, owned, in_deck)),
                            TextFont {
                                font_size: 11.0,
                                ..default()
                            },
                            TextColor(Color::srgb(0.95, 0.92, 0.72)),
                        ));
                    });
                }
            }
        });
    });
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
