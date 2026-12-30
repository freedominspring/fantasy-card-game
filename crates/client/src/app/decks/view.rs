//! Collection, deck workshop and save slots share a single focusable UI.
use super::*;
use DeckAction as D;
use DeckPanel as P;
use UiAction as U;

const GOLD: Color = Color::srgb(1., 0.83, 0.52);
const SEA: Color = Color::srgb(0.49, 0.95, 0.84);
const PAPER: Color = Color::srgb(0.98, 0.96, 0.90);
const MUTED: Color = Color::srgb(0.76, 0.81, 0.85);
const INK: Color = Color::srgba(0.035, 0.074, 0.125, 0.94);
const SLATE: Color = Color::srgb(0.115, 0.205, 0.295);
const ACTIVE: Color = Color::srgb(0.07, 0.46, 0.415);
const WARN: Color = Color::srgb(0.57, 0.20, 0.15);
const TRIM: Color = Color::srgba(0.78, 0.64, 0.43, 0.54);

fn column(width: Val) -> Node {
    Node {
        width,
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(6.),
        flex_shrink: 0.,
        ..default()
    }
}

fn surface(mut node: Node) -> impl Bundle {
    node.padding = UiRect::all(Val::Px(10.));
    node.border = UiRect::all(Val::Px(1.));
    (
        node,
        BackgroundColor(INK),
        BorderColor(TRIM),
        BorderRadius::all(Val::Px(7.)),
    )
}

fn row(b: &mut ChildBuilder, children: impl FnOnce(&mut ChildBuilder)) {
    b.spawn(Node {
        width: Val::Percent(100.),
        flex_shrink: 0.,
        align_items: AlignItems::Center,
        flex_wrap: FlexWrap::Wrap,
        column_gap: Val::Px(6.),
        row_gap: Val::Px(5.),
        ..default()
    })
    .with_children(children);
}

fn text(b: &mut ChildBuilder, value: impl Into<String>, size: f32, color: Color) {
    b.spawn((
        Text::new(value.into()),
        TextFont {
            font_size: size,
            ..default()
        },
        TextColor(color),
        TextLayout::new_with_justify(JustifyText::Center),
        Node {
            max_width: Val::Percent(100.),
            ..default()
        },
    ));
}

fn button(b: &mut ChildBuilder, title: &str, action: UiAction, tone: Color) {
    let bright = tone == ACTIVE;
    b.spawn((
        Button,
        action,
        Node {
            min_height: Val::Px(42.),
            min_width: Val::Px(40.),
            flex_grow: 1.,
            padding: UiRect::axes(Val::Px(10.), Val::Px(6.)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(Val::Px(1.)),
            ..default()
        },
        theater::ButtonSpring::new(tone),
        BackgroundColor(tone),
        BorderRadius::all(Val::Px(6.)),
        BorderColor(if bright { GOLD } else { TRIM }),
    ))
    .with_children(|btn| text(btn, title, 16., if bright { PAPER } else { Color::WHITE }));
}

fn choice(b: &mut ChildBuilder, title: &str, action: D, active: bool) {
    button(
        b,
        title,
        U::Deck(action),
        if active { ACTIVE } else { SLATE },
    );
}

fn confirmation(b: &mut ChildBuilder, ui: &CollectionScreenState, title: &str, prompt: DeckPrompt) {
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
    let bg = if matches!(prompt, DeckPrompt::Delete(_)) {
        WARN
    } else {
        ACTIVE
    };
    button(b, name, U::Deck(D::Confirm(prompt)), bg);
}

fn counts(db: &CardDatabase, cards: &[String]) -> [usize; 4] {
    let mut kinds = [0usize; 4];
    for def in cards.iter().filter_map(|id| db.get(id)) {
        kinds[match def.card_type {
            CardType::Land => 0,
            CardType::Soldier => 1,
            CardType::Spell => 2,
            CardType::Relic => 3,
        }] += 1;
    }
    kinds
}

fn summary(db: &CardDatabase, cards: &[String]) -> String {
    let [lands, soldiers, spells, relics] = counts(db, cards);
    format!("{lands} lands    {soldiers} soldiers    {spells} spells    {relics} relics")
}

fn header(b: &mut ChildBuilder, app: &GameAppState) {
    let ui = &app.collection_ui;
    let title = match ui.panel {
        P::New => "New deck",
        P::Build => "Auto-fill",
        P::Saved => "Saved decks",
        P::Rename(_) => "Rename deck",
        P::Search => "Find cards",
        P::Swap => "Swap a card",
        P::Collection if ui.deck_only => "Active deck",
        P::Collection => "Collection",
    };
    let deck = &app.profile.active_deck;
    let total = deck.len();
    let compact = app.ui_bounds().width() < 680.;
    if ui.panel == P::New {
        text(b, title, if compact { 24. } else { 31. }, GOLD);
        if !ui.status_message.is_empty() {
            text(b, &ui.status_message, 16., GOLD);
        }
        return;
    }
    let valid = app.profile.deck_status(&app.db);
    let state = match &valid {
        Ok(_) => "Ready".to_owned(),
        Err(_) if total < DECK_SIZE => format!("{} to go", DECK_SIZE - total),
        Err(_) => "Review".to_owned(),
    };
    let accent = if valid.is_ok() { SEA } else { GOLD };
    row(b, |h| {
        text(h, title, if compact { 22. } else { 29. }, GOLD);
        h.spawn(Node {
            flex_grow: 1.,
            ..default()
        });
        if !compact {
            text(h, summary(&app.db, deck), 16., MUTED);
            h.spawn(Node {
                flex_grow: 1.,
                ..default()
            });
        }
        text(
            h,
            format!("{total} / {DECK_SIZE}   •   {state}"),
            if compact { 15. } else { 20. },
            accent,
        );
    });
    b.spawn((
        Node {
            width: Val::Percent(100.),
            height: Val::Px(4.),
            ..default()
        },
        BackgroundColor(SLATE),
    ))
    .with_children(|bar| {
        bar.spawn((
            Node {
                width: Val::Percent(100. * total.min(DECK_SIZE) as f32 / DECK_SIZE as f32),
                height: Val::Percent(100.),
                ..default()
            },
            BackgroundColor(accent),
        ));
    });
    if !ui.status_message.is_empty() {
        text(b, &ui.status_message, 16., GOLD);
    } else if let Err(problem) = valid {
        if total >= DECK_SIZE && ui.panel == P::Collection {
            text(b, problem, 16., GOLD);
        }
    }
}

fn toolbar(b: &mut ChildBuilder, app: &GameAppState) {
    let ui = &app.collection_ui;
    let narrow = app.ui_bounds().width() < 560.;
    row(b, |r| {
        if ui.panel == P::Collection {
            choice(r, "New deck", D::Show(P::New), true);
        } else {
            choice(r, "Back to cards", D::Show(P::Collection), false);
        }
        if ui.panel != P::Build {
            choice(r, "Auto-fill", D::Show(P::Build), false);
        }
        if ui.panel != P::Saved {
            choice(
                r,
                if narrow { "Saved" } else { "Saved decks" },
                D::Show(P::Saved),
                false,
            );
        }
        choice(r, "Save copy", D::Copy, false);
        if app.profile.deck_status(&app.db).is_ok() {
            button(r, "Test vs AI", U::StartMatch(Difficulty::Easy), SLATE);
        }
        if ui.panel == P::Collection {
            button(r, "Menu", U::BackToMenu, SLATE);
        }
    });
}

fn build_saved(b: &mut ChildBuilder, app: &GameAppState) {
    let ui = &app.collection_ui;
    if app.profile.saved_decks.is_empty() {
        text(
            b,
            "Save a copy to keep a deck or unfinished draft here.",
            17.,
            MUTED,
        );
    }
    for (index, saved) in app.profile.saved_decks.iter().enumerate().rev() {
        b.spawn(surface(column(Val::Percent(100.))))
            .with_children(|slot| {
                row(slot, |r| {
                    text(r, &saved.name, 21., PAPER);
                    text(r, format!("{} / 40", saved.cards.len()), 16., GOLD);
                    if saved.cards == app.profile.active_deck {
                        text(r, "Active", 16., SEA);
                    }
                });
                text(slot, summary(&app.db, &saved.cards), 15., MUTED);
                row(slot, |r| {
                    confirmation(r, ui, "Load", DeckPrompt::Load(index));
                    choice(r, "Rename", D::Show(P::Rename(index)), false);
                    confirmation(r, ui, "Delete", DeckPrompt::Delete(index));
                });
            });
    }
    text(b, "Starter decks", 21., GOLD);
    row(b, |r| {
        for i in 0..app.profile.starter_decks.len() {
            confirmation(r, ui, &format!("Starter {}", i + 1), DeckPrompt::Starter(i));
        }
    });
}

fn build_name(b: &mut ChildBuilder, ui: &CollectionScreenState) {
    let search = ui.panel == P::Search;
    text(
        b,
        if search {
            "Search by card name, number or rules text"
        } else {
            "Type or select a name below"
        },
        16.,
        MUTED,
    );
    b.spawn(surface(column(Val::Percent(100.))))
        .with_children(|entry| {
            text(entry, format!("{}_", ui.deck_name), 24., SEA);
        });
    row(b, |r| {
        choice(
            r,
            if search { "Search" } else { "Save name" },
            D::ApplyName,
            true,
        );
        choice(
            r,
            "Cancel",
            D::Show(if search { P::Collection } else { P::Saved }),
            false,
        );
        choice(r, "Clear", D::Clear, false);
        choice(r, "Backspace", D::Erase, false);
        choice(r, "Space", D::Character(' '), false);
    });
    for keys in ["1234567890", "QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM-"] {
        row(b, |r| {
            for ch in keys.chars() {
                choice(r, &ch.to_string(), D::Character(ch), false);
            }
        });
    }
}

fn build_swap(b: &mut ChildBuilder, app: &GameAppState) {
    let ui = &app.collection_ui;
    let Some(incoming) = app.db.get(&ui.swap_in) else {
        return;
    };
    text(
        b,
        format!("Choose a card to replace with {}.", incoming.name),
        18.,
        GOLD,
    );
    choice(b, "Cancel swap", D::Show(P::Collection), false);
    let mut cards = app.profile.active_deck.clone();
    cards.sort();
    cards.dedup();
    for id in cards {
        if id == incoming.id {
            continue;
        }
        let Some(card) = app.db.get(&id) else {
            continue;
        };
        let locked = ui.locked_ids.contains(&id);
        let kind = card.card_type;
        let count = app.profile.deck_count(&id);
        let name = format!(
            "{}   ×{count}     •     {kind:?}{}",
            card.name,
            if locked {
                "   •   Locked for auto-fill"
            } else {
                ""
            }
        );
        button(
            b,
            &name,
            U::Deck(D::Replace(id)),
            faction_color(card.factions.first().copied()),
        );
    }
}

/// Show only cards that would actually make the deck. Reserve space while art
/// loads so that confirming a build never moves underneath a held finger.
fn preview_fan(
    b: &mut ChildBuilder,
    app: &mut GameAppState,
    server: &AssetServer,
    images: &Assets<Image>,
    cards: &[String],
) {
    let area = app.ui_bounds().size();
    let controls = if area.x < 680. { 548. } else { 420. };
    let w = ((area.y - controls) / 1.7).min(area.x * 0.19).min(138.);
    if w < 58. {
        return;
    }
    let mut seen = HashSet::new();
    let picks: Vec<_> = cards
        .iter()
        .filter(|id| {
            seen.insert(*id)
                && app
                    .db
                    .get(id)
                    .is_some_and(|card| card.card_type != CardType::Land)
        })
        .take(5)
        .collect();
    if picks.is_empty() {
        return;
    }
    b.spawn(Node {
        width: Val::Px(w),
        height: Val::Px(1.67 * w),
        align_self: AlignSelf::Center,
        flex_shrink: 0.,
        ..default()
    })
    .with_children(|fan| {
        for (i, id) in picks.iter().enumerate() {
            let Some(image) = try_load_card_art(app, server, images, id) else {
                continue;
            };
            let side = i as f32 - (picks.len() - 1) as f32 / 2.;
            fan.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(side * w * 0.81),
                    top: Val::Px(w * (0.04 + side * side * 0.03)),
                    width: Val::Px(w),
                    height: Val::Px(w * 1.4),
                    ..default()
                },
                ImageNode::new(image),
                Transform::from_rotation(Quat::from_rotation_z(side * 0.105)),
                ZIndex(4 - (side.abs() * 2.) as i32),
            ));
        }
    });
}

fn build_fill(
    b: &mut ChildBuilder,
    app: &mut GameAppState,
    server: &AssetServer,
    images: &Assets<Image>,
) {
    let ui = &app.collection_ui;
    let new = ui.panel == P::New;
    let locks = HashSet::new();
    let locked_ids = if new { &locks } else { &ui.locked_ids };
    let preview = app
        .profile
        .preview_fill(&app.db, &ui.auto_factions, locked_ids, ui.targets);
    if new {
        text(b, "Build from your owned cards or start empty. Your previous deck stays available under Saved.", 17., MUTED);
    } else {
        let count = app
            .profile
            .active_deck
            .iter()
            .filter(|id| locked_ids.contains(*id))
            .count();
        text(
            b,
            format!("{count} locked cards will stay. Lock individual cards in your active deck."),
            17.,
            MUTED,
        );
        row(b, |r| {
            choice(r, "Keep current cards", D::LockCurrent, false);
            choice(r, "Unlock all", D::ClearLocks, false);
        });
    }
    b.spawn(surface(column(Val::Percent(100.)))).with_children(|mix| {
        text(mix, "Choose up to two factions", 21., GOLD);
        row(mix, |r| {
            choice(r, "Best fit", D::Reset, ui.auto_factions.is_empty());
            for faction in Faction::FIVE {
                let on = ui.auto_factions.contains(&faction);
                let name = if on { format!("+ {faction:?}") } else { format!("{faction:?}") };
                button(r, &name, U::Deck(D::ChooseFaction(faction)), if on { ACTIVE } else { faction_color(Some(faction)) });
            }
        });
        text(mix, "Preferred mix   •   40 cards", 21., GOLD);
        row(mix, |r| {
            for (i, title) in ["Lands", "Soldiers", "Spells", "Relics"].iter().enumerate() {
                r.spawn(Node {
                    flex_grow: 1.,
                    column_gap: Val::Px(5.),
                    align_items: AlignItems::Center,
                    ..default()
                }).with_children(|stepper| {
                    choice(stepper, "−", D::Adjust(i, -1), false);
                    text(stepper, format!("{} {}", ui.targets[i], title), 16., PAPER);
                    choice(stepper, "+", D::Adjust(i, 1), false);
                });
            }
        });
        text(mix, "Changing one count balances the others. Missing types can be filled with other owned cards.", 15., MUTED);
    });
    if let (true, Ok(cards)) = (new, &preview) {
        preview_fan(b, app, server, images, cards);
    }
    let ui = &app.collection_ui;
    b.spawn(surface(column(Val::Percent(100.)))).with_children(|result| {
        match &preview {
            Ok(cards) => {
                let factions = Faction::FIVE.iter().filter(|&&f| cards.iter().any(|id| app.db.get(id).is_some_and(|c| c.is_basic_land() && c.is_faction(f))))
                    .map(|f| format!("{f:?}")).collect::<Vec<_>>().join(" + ");
                text(result, format!("{factions}    •    Ready to play"), 22., SEA);
                text(result, summary(&app.db, cards), 17., PAPER);
            }
            Err(_) => text(result, "This mix needs more matching cards. Try Best fit, raise the land count or release a lock.", 16., GOLD),
        }
        row(result, |r| {
            if new {
                choice(r, "Build & save", D::Create, preview.is_ok());
                choice(r, "Start empty", D::Empty, false);
                choice(r, "Cancel", D::Show(P::Collection), false);
            } else {
                confirmation(r, ui, "Fill deck", DeckPrompt::Fill);
            }
        });
    });
}

fn filters(b: &mut ChildBuilder, ui: &CollectionScreenState) {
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
    b.spawn(surface(column(Val::Percent(100.))))
        .with_children(|panel| {
            row(panel, |r| {
                button(
                    r,
                    "All factions",
                    U::FilterFaction(None),
                    if ui.filter_faction.is_none() {
                        ACTIVE
                    } else {
                        SLATE
                    },
                );
                for f in Faction::FIVE.into_iter().chain([Faction::Colorless]) {
                    let on = ui.filter_faction == Some(f);
                    button(
                        r,
                        &format!("{f:?}"),
                        U::FilterFaction(Some(f)),
                        if on { ACTIVE } else { faction_color(Some(f)) },
                    );
                }
            });
            row(panel, |r| {
                for (i, title) in labels.iter().enumerate() {
                    choice(r, title, D::CycleFilter(i), ui.filters[i] > 0);
                }
                choice(r, "Clear filters", D::ResetFilters, false);
            });
        });
}

#[derive(Debug)]
struct Grid {
    body: f32,
    detail: f32,
    columns: usize,
    tile: f32,
    face: f32,
}

impl Grid {
    fn new(size: Vec2) -> Self {
        let width = (size.x.floor() - 8.).max(1.);
        let detail = if width >= 665. {
            (width * 0.27).clamp(205., 304.)
        } else {
            0.
        };
        let body = if detail > 0. {
            width - detail - 12.
        } else {
            width
        };
        let columns = ((body / 157.).floor() as usize).clamp(if body < 205. { 1 } else { 2 }, 6);
        let tile = ((body - 8. * (columns - 1) as f32) / columns as f32).floor();
        let reserved = if detail > 0. { 173. } else { 300. };
        let face = ((size.y - reserved - 146.) / 2.8)
            .clamp(65., 147.)
            .min((tile - 14.).max(1.));
        Self {
            body,
            detail,
            columns,
            tile,
            face,
        }
    }
}

fn face(b: &mut ChildBuilder, handle: Option<&Handle<Image>>, width: f32) {
    let node = Node {
        width: Val::Px(width),
        height: Val::Px(width * 1.4),
        align_self: AlignSelf::Center,
        flex_shrink: 0.,
        ..default()
    };
    if let Some(image) = handle {
        b.spawn((node, ImageNode::new(image.clone())));
    } else {
        b.spawn((node, BackgroundColor(SLATE)));
    }
}

struct Browser<'a> {
    app: &'a GameAppState,
    grid: Grid,
    ids: Vec<String>,
    art: HashMap<String, Handle<Image>>,
    owned: HashMap<String, usize>,
}

impl Browser<'_> {
    fn quantity(&self, card: &CardDef) -> String {
        let n = self.app.profile.deck_count(&card.id);
        let have = if card.is_basic_land() {
            "∞".into()
        } else {
            self.owned
                .get(&card.id)
                .copied()
                .unwrap_or_default()
                .to_string()
        };
        format!("Owned {have}    Deck {n}")
    }

    fn cards(&self, b: &mut ChildBuilder) {
        let ui = &self.app.collection_ui;
        b.spawn(Node {
            width: Val::Px(self.grid.body),
            column_gap: Val::Px(8.),
            row_gap: Val::Px(8.),
            flex_shrink: 0.,
            flex_wrap: FlexWrap::Wrap,
            align_content: AlignContent::FlexStart,
            ..default()
        })
        .with_children(|tiles| {
            for id in &self.ids {
                let Some(card) = self.app.db.get(id) else {
                    continue;
                };
                let selected = *id == ui.selected_card_id;
                let color = faction_color(card.factions.first().copied());
                let background = color.mix(&INK, if selected { 0.20 } else { 0.63 });
                tiles
                    .spawn((
                        Button,
                        U::SelectCard(id.clone()),
                        Node {
                            width: Val::Px(self.grid.tile),
                            border: UiRect::all(Val::Px(2.)),
                            padding: UiRect::all(Val::Px(5.)),
                            row_gap: Val::Px(3.),
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        BackgroundColor(background),
                        BorderRadius::all(Val::Px(7.)),
                        BorderColor(if selected { GOLD } else { color }),
                    ))
                    .with_children(|tile| {
                        face(tile, self.art.get(id), self.grid.face);
                        let title = if ui.locked_ids.contains(id) {
                            format!("{} • Locked", card.name)
                        } else {
                            card.name.clone()
                        };
                        text(
                            tile,
                            title,
                            if self.grid.tile >= 160. { 16. } else { 14. },
                            PAPER,
                        );
                        text(
                            tile,
                            self.quantity(card),
                            if self.grid.tile >= 145. { 14. } else { 12. },
                            if self.app.profile.deck_count(id) > 0 {
                                SEA
                            } else {
                                MUTED
                            },
                        );
                    });
            }
        });
    }

    fn detail(&self, b: &mut ChildBuilder) {
        let ui = &self.app.collection_ui;
        let id = &ui.selected_card_id;
        let Some(card) = self.app.db.get(id) else {
            return;
        };
        let wide = self.grid.detail > 0.;
        let width = if wide {
            Val::Px(self.grid.detail)
        } else {
            Val::Percent(100.)
        };
        let copies = self.app.profile.deck_count(id);
        b.spawn(surface(column(width))).with_children(|panel| {
            if wide && self.app.ui_bounds().height() >= 500. {
                face(panel, self.art.get(id), (self.grid.face * 1.4).min(178.));
            }
            text(panel, &card.name, if wide { 21. } else { 17. }, GOLD);
            if wide {
                text(
                    panel,
                    format!(
                        "#{}    {:?}    •    Cost {}",
                        card.id,
                        card.card_type,
                        card.cost.total(0)
                    ),
                    15.,
                    PAPER,
                );
                text(panel, self.quantity(card), 15., SEA);
            }
            row(panel, |r| {
                let (title, action, available) = add_action(self.app, id);
                button(r, title, action, if available { ACTIVE } else { INK });
                if copies > 0 {
                    button(r, "Remove", U::RemoveCardFromDeck(id.clone()), WARN);
                }
                button(r, "Inspect", U::InspectCard(id.clone()), SLATE);
                if copies > 0 {
                    let locked = ui.locked_ids.contains(id);
                    choice(
                        r,
                        if locked { "Unlock" } else { "Lock" },
                        D::ToggleLock(id.clone()),
                        locked,
                    );
                }
            });
            if wide {
                text(
                    panel,
                    self.app.profile.format_supply_badge(card),
                    14.,
                    MUTED,
                );
                if !card.rules_text.is_empty() {
                    text(panel, &card.rules_text, 15., PAPER);
                }
            }
        });
    }
}

fn collection(
    col: &mut ChildBuilder,
    app: &mut GameAppState,
    server: &AssetServer,
    images: &Assets<Image>,
) {
    let grid = Grid::new(app.ui_bounds().size());
    let mut owned = HashMap::new();
    for inst in &app.profile.collection.owned {
        *owned.entry(inst.card_id.clone()).or_insert(0usize) += 1;
    }
    let ui = &mut app.collection_ui;
    let query = ui.query.to_ascii_lowercase();
    let mut ids: Vec<_> = app
        .db
        .all()
        .iter()
        .filter(|c| {
            ui.filter_faction.is_none_or(|f| c.is_faction(f))
                && (!ui.owned_only || c.is_basic_land() || owned.contains_key(&c.id))
                && matches_filters(c, ui.filters)
                && (!ui.deck_only || app.profile.deck_count(&c.id) > 0)
                && (query.is_empty()
                    || c.id.contains(&query)
                    || c.name.to_ascii_lowercase().contains(&query)
                    || c.rules_text.to_ascii_lowercase().contains(&query))
        })
        .collect();
    // Lead with playable cards on phones where basic lands alone fill page one.
    ids.sort_unstable_by_key(|card| (card.is_basic_land(), &card.id));
    let per_page = grid.columns * 2;
    let max = ids.len().saturating_sub(1) / per_page;
    ui.page = ui.page.min(max);
    let filter_count =
        ui.filters.iter().filter(|&&n| n != 0).count() + usize::from(ui.filter_faction.is_some());
    let narrow = grid.detail == 0.;
    row(col, |r| {
        button(
            r,
            if ui.deck_only {
                "Collection"
            } else {
                "My deck"
            },
            U::ToggleDeckOnly,
            if ui.deck_only { ACTIVE } else { SLATE },
        );
        button(
            r,
            if ui.owned_only { "Owned" } else { "All cards" },
            U::ToggleOwnedOnly,
            if ui.owned_only { ACTIVE } else { SLATE },
        );
        choice(r, "Search", D::Show(P::Search), !query.is_empty());
        let title = if filter_count == 0 {
            "Filters".into()
        } else {
            format!("Filters ({filter_count})")
        };
        choice(
            r,
            &title,
            D::ToggleFilters,
            ui.show_filters || filter_count > 0,
        );
        if !narrow {
            pages(r, ui.page, max, ids.len());
        }
    });
    if ui.show_filters {
        filters(col, ui);
    }
    if !ui.query.is_empty() {
        row(col, |r| {
            text(r, format!("Results for “{}”", ui.query), 16., GOLD);
            if !ui.show_filters {
                choice(r, "Clear filters", D::ResetFilters, false);
            }
        });
    }
    if ids.is_empty() {
        ui.selected_card_id.clear();
        text(
            col,
            if app.profile.active_deck.is_empty() && ui.deck_only {
                "Your deck is empty. Choose Collection to add your first card."
            } else {
                "No cards match your filters."
            },
            17.,
            PAPER,
        );
        if ui.query.is_empty() && !ui.show_filters {
            choice(col, "Clear filters", D::ResetFilters, false);
        }
        return;
    }
    if narrow {
        row(col, |r| pages(r, ui.page, max, ids.len()));
    }
    let page: Vec<_> = ids
        .into_iter()
        .skip(ui.page * per_page)
        .take(per_page)
        .map(|c| c.id.clone())
        .collect();
    if !page.contains(&ui.selected_card_id) {
        ui.selected_card_id.clone_from(&page[0]);
    }
    let art = page
        .iter()
        .filter_map(|id| try_load_card_art(app, server, images, id).map(|h| (id.clone(), h)))
        .collect();
    let browser = Browser {
        app,
        grid,
        ids: page,
        art,
        owned,
    };
    if narrow {
        browser.detail(col);
        browser.cards(col);
    } else {
        col.spawn(Node {
            width: Val::Percent(100.),
            flex_shrink: 0.,
            align_items: AlignItems::FlexStart,
            column_gap: Val::Px(12.),
            ..default()
        })
        .with_children(|body| {
            browser.cards(body);
            browser.detail(body);
        });
    }
    let mut curve = [0usize; 7];
    for card in app
        .profile
        .active_deck
        .iter()
        .filter_map(|id| app.db.get(id))
    {
        if card.card_type != CardType::Land {
            curve[card.cost.total(1).clamp(1, 7) as usize - 1] += 1;
        }
    }
    if narrow {
        text(col, summary(&app.db, &app.profile.active_deck), 15., MUTED);
    }
    text(
        col,
        format!(
            "Cost 1 to 7+     •     {}",
            curve.map(|n| n.to_string()).join("   /   ")
        ),
        15.,
        GOLD,
    );
}

fn pages(b: &mut ChildBuilder, page: usize, max: usize, total: usize) {
    button(b, "Prev", U::CollectionPage(-1), SLATE);
    text(
        b,
        format!("{} / {}   •   {total} cards", page + 1, max + 1),
        15.,
        MUTED,
    );
    button(b, "Next", U::CollectionPage(1), SLATE);
}

pub(super) fn build(
    root: &mut ChildBuilder,
    app: &mut GameAppState,
    server: &AssetServer,
    images: &Assets<Image>,
) {
    let mut layout = column(Val::Percent(100.));
    layout.padding = UiRect::all(Val::Px(4.));
    if app.collection_ui.panel != P::Collection {
        layout.max_width = Val::Px(970.);
        layout.align_self = AlignSelf::Center;
    }
    root.spawn(layout).with_children(|col| {
        header(col, app);
        match app.collection_ui.panel {
            P::Search | P::Rename(_) => build_name(col, &app.collection_ui),
            P::New => build_fill(col, app, server, images),
            P::Swap => build_swap(col, app),
            panel => {
                toolbar(col, app);
                match panel {
                    P::Saved => build_saved(col, app),
                    P::Build => build_fill(col, app, server, images),
                    _ => collection(col, app, server, images),
                }
            }
        }
    });
}
