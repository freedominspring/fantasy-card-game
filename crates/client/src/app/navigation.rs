//! Universal focus navigation shared by keyboard, gamepads, and TV remotes.
//! Every rendered UiAction is discovered from the UI hierarchy, so newly added
//! pointer controls automatically become reachable without a pointer.
use super::*;
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchInput;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct NavContext {
    pub screen: AppScreen,
    layer: u8,
}

pub(super) fn context(app: &GameAppState) -> NavContext {
    let layer = if app.tutorial_open {
        2
    } else if app.screen == AppScreen::Match && app.picker.is_some() {
        1
    } else {
        0
    };
    NavContext {
        screen: app.screen,
        layer,
    }
}

#[derive(Debug, Clone)]
struct SavedFocus {
    ctx: NavContext,
    key: Option<String>,
    index: usize,
}

#[derive(Default, Debug)]
pub(super) struct FocusNav {
    ctx: Option<NavContext>,
    pub key: Option<String>,
    index: usize,
    pub visible: bool,
    pub pending: Vec<UiAction>,
    saved: Vec<SavedFocus>,
    scroll: [f32; 3],
    pub follow: bool,
    stick: i8,
    stick_since: Option<Instant>,
    stick_repeat: bool,
    pub inspecting: bool,
    pub(super) touch: Option<(u64, Vec2)>,
    applied_scroll: HashMap<Entity, f32>,
}

#[derive(Component, Clone, Copy)]
pub(super) struct ScrollArea(pub usize);

#[derive(Component)]
pub(super) struct FocusHighlight;

#[derive(Clone, Debug)]
pub(super) struct Control {
    pub entity: Entity,
    pub action: UiAction,
    pub key: String,
    rect: Option<Rect>,
}

#[derive(SystemParam)]
pub(super) struct UiTree<'w, 's> {
    roots: Query<'w, 's, Entity, With<UiRoot>>,
    children: Query<'w, 's, &'static Children>,
    actions: Query<'w, 's, &'static UiAction>,
    geometry: Query<'w, 's, (&'static GlobalTransform, &'static ComputedNode)>,
}

pub(super) fn allowed(app: &GameAppState, action: &UiAction) -> bool {
    match context(app).layer {
        2 => matches!(
            action,
            UiAction::TutorialNext
                | UiAction::TutorialPrev
                | UiAction::TutorialToggleDeep
                | UiAction::TutorialClose
        ),
        1 => matches!(action, UiAction::PickerChoose(_) | UiAction::PickerCancel),
        _ => !matches!(
            action,
            UiAction::TutorialNext
                | UiAction::TutorialPrev
                | UiAction::TutorialToggleDeep
                | UiAction::TutorialClose
                | UiAction::PickerChoose(_)
                | UiAction::PickerCancel
        ),
    }
}

impl UiTree<'_, '_> {
    pub(super) fn controls(&self, app: &GameAppState) -> Vec<Control> {
        let mut roots: Vec<Entity> = self.roots.iter().collect();
        roots.sort_by_key(|e| e.index());
        let mut stack: Vec<Entity> = roots.into_iter().rev().collect();
        let mut out: Vec<Control> = Vec::new();
        let mut seen: HashMap<String, usize> = HashMap::new();
        while let Some(e) = stack.pop() {
            if let Ok(action) = self.actions.get(e) {
                if allowed(app, action) {
                    let base = format!("{:?}", action);
                    let n = seen.entry(base.clone()).or_insert(0);
                    let key = format!("{}#{}", base, n);
                    *n += 1;
                    let rect = self.geometry.get(e).ok().and_then(|(g, c)| {
                        (c.size() != Vec2::ZERO)
                            .then(|| Rect::from_center_size(g.translation().truncate(), c.size()))
                    });
                    out.push(Control {
                        entity: e,
                        action: action.clone(),
                        key,
                        rect,
                    });
                }
            }
            if let Ok(ch) = self.children.get(e) {
                stack.extend(ch.iter().rev().copied());
            }
        }
        out
    }
}

pub(super) fn sync(app: &mut GameAppState) {
    let ctx = context(app);
    if app.nav.ctx == Some(ctx) {
        return;
    }
    let previous = app.nav.ctx;
    let nav = &mut app.nav;
    match previous {
        Some(prev) if prev.screen == ctx.screen && ctx.layer > prev.layer => {
            nav.saved.push(SavedFocus {
                ctx: prev,
                key: nav.key.take(),
                index: nav.index,
            });
            nav.index = 0;
        }
        Some(prev) if prev.screen == ctx.screen && ctx.layer < prev.layer => {
            nav.key = None;
            nav.index = 0;
            if let Some(pos) = nav.saved.iter().rposition(|s| s.ctx == ctx) {
                let saved = nav.saved.remove(pos);
                nav.saved.truncate(pos);
                nav.key = saved.key;
                nav.index = saved.index;
            }
        }
        _ => {
            nav.saved.clear();
            nav.key = None;
            nav.index = 0;
            nav.scroll = [0.0; 3];
            if previous.is_some() {
                nav.inspecting = false;
                app.hovered_card = None;
            }
        }
    }
    if ctx.layer != 0 {
        app.nav.scroll[ctx.layer as usize] = 0.0;
    }
    app.nav.ctx = Some(ctx);
    app.nav.follow = true;
}

pub(super) fn selected(app: &mut GameAppState, controls: &[Control]) -> Option<usize> {
    sync(app);
    if controls.is_empty() {
        return None;
    }
    let idx = if let Some(key) = &app.nav.key {
        controls
            .iter()
            .position(|c| &c.key == key)
            .unwrap_or_else(|| app.nav.index.min(controls.len() - 1))
    } else {
        let preferred = |c: &Control| match c.action {
            UiAction::TutorialNext => app.tutorial_open,
            UiAction::PlayHandCard(0) => app.screen == AppScreen::Match,
            _ => false,
        };
        controls.iter().position(preferred).unwrap_or(0)
    };
    set_focus(app, controls, idx);
    Some(idx)
}

fn set_focus(app: &mut GameAppState, controls: &[Control], idx: usize) {
    let c = &controls[idx];
    if app.nav.key.as_ref() != Some(&c.key) {
        app.nav.follow = true;
    }
    app.nav.key = Some(c.key.clone());
    app.nav.index = idx;
    if let UiAction::PickerChoose(i) = c.action {
        app.picker_focus = i;
    }
}

fn spatial(controls: &[Control], idx: usize, down: bool) -> Option<usize> {
    let origin = controls[idx].rect?.center();
    controls
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != idx)
        .filter_map(|(i, c)| {
            let p = c.rect?.center();
            let dy = if down { p.y - origin.y } else { origin.y - p.y };
            if dy <= 4.0 {
                return None;
            }
            let dx = (p.x - origin.x).abs();
            Some((i, dy + 2.0 * dx))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

pub(super) fn card_for(app: &GameAppState, action: &UiAction) -> Option<String> {
    let permanents = || -> &[fcg_core::state::Permanent] {
        if app.match_mode == MatchMode::LanGuest {
            app.lan
                .guest_view
                .as_ref()
                .map(|v| v.permanents.as_slice())
                .unwrap_or(&[])
        } else {
            app.match_state
                .as_ref()
                .map(|s| s.permanents.as_slice())
                .unwrap_or(&[])
        }
    };
    let hand = || -> &[String] {
        if app.match_mode == MatchMode::LanGuest {
            app.lan
                .guest_view
                .as_ref()
                .map(|v| v.my_hand.as_slice())
                .unwrap_or(&[])
        } else {
            app.match_state
                .as_ref()
                .map(|s| s.player(PlayerId::P0).hand.as_slice())
                .unwrap_or(&[])
        }
    };
    let perm = |id: u64| {
        permanents()
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.card_id.clone())
    };
    let card = match action {
        UiAction::PlayHandCard(i) => hand().get(*i).cloned(),
        UiAction::PermanentClicked(id) => perm(*id),
        UiAction::SelectCard(id)
        | UiAction::AddCardToDeck(id)
        | UiAction::RemoveCardFromDeck(id)
        | UiAction::InspectCard(id) => Some(id.clone()),
        UiAction::TradeToggleOffer(serial) => app
            .profile
            .collection
            .owned
            .iter()
            .find(|c| &c.serial == serial)
            .map(|c| c.card_id.clone()),
        UiAction::PickerChoose(i) => {
            let opt = app.picker.as_ref()?.options.get(*i)?;
            if let Some(id) = opt.permanent {
                perm(id)
            } else if let Action::DiscardCard { hand_index } = opt.action {
                hand().get(hand_index).cloned()
            } else {
                None
            }
        }
        _ => None,
    }?;
    app.db.get(&card).map(|_| card)
}

fn close_inspection(app: &mut GameAppState) {
    if app.nav.inspecting {
        app.nav.inspecting = false;
        app.hovered_card = None;
        app.dirty = true;
    }
}

pub(super) fn handle(app: &mut GameAppState, input: SemanticUiAction, controls: &[Control]) {
    use SemanticUiAction as S;
    let current = selected(app, controls);
    app.nav.visible = true;

    let manual_scroll = match input {
        S::ScrollHandLeft => Some(-1.0),
        S::ScrollHandRight => Some(1.0),
        _ => None,
    };
    if let Some(dir) = manual_scroll {
        scroll_by(app, dir * 240.0);
        return;
    }

    match input {
        S::NavigateLeft
        | S::NavigateRight
        | S::NavigateUp
        | S::NavigateDown
        | S::CycleZoneNext
        | S::CycleZonePrev => {
            if let Some(i) = current {
                let len = controls.len() as isize;
                let delta = match input {
                    S::NavigateLeft | S::NavigateUp => -1,
                    S::CycleZoneNext => 6,
                    S::CycleZonePrev => -6,
                    _ => 1,
                };
                let vertical = match input {
                    S::NavigateUp => Some(false),
                    S::NavigateDown => Some(true),
                    _ => None,
                };
                let next = vertical
                    .and_then(|down| spatial(controls, i, down))
                    .unwrap_or_else(|| (i as isize + delta).rem_euclid(len) as usize);
                set_focus(app, controls, next);
                app.nav.follow = true;
                if app.nav.inspecting {
                    app.hovered_card = card_for(app, &controls[next].action);
                    app.nav.inspecting = app.hovered_card.is_some();
                    app.dirty = true;
                }
            }
        }
        S::Confirm | S::Select => {
            if let Some(i) = current {
                app.nav.pending.push(controls[i].action.clone());
            }
        }
        S::Back => {
            if app.nav.inspecting {
                close_inspection(app);
            } else if app.tutorial_open {
                app.nav.pending.push(UiAction::TutorialClose);
            } else if context(app).layer == 1 {
                app.nav.pending.push(UiAction::PickerCancel);
            } else if app.screen == AppScreen::MainMenu && app.show_settings {
                app.nav.pending.push(UiAction::ToggleSettings);
            } else if app.screen == AppScreen::LanTrade {
                app.nav.pending.push(UiAction::OpenLanLobby);
            } else if app.screen != AppScreen::MainMenu {
                app.nav.pending.push(UiAction::BackToMenu);
            }
        }
        S::Inspect => {
            if app.nav.inspecting {
                close_inspection(app);
            } else if !app.tutorial_open {
                if let Some(card) = current.and_then(|i| card_for(app, &controls[i].action)) {
                    app.hovered_card = Some(card);
                    app.nav.inspecting = true;
                    app.dirty = true;
                }
            }
        }
        S::OpenMenu => {
            if app.nav.inspecting || app.tutorial_open || context(app).layer == 1 {
                handle(app, S::Back, controls);
            } else if let Some(i) = controls
                .iter()
                .position(|c| matches!(c.action, UiAction::BackToMenu))
            {
                set_focus(app, controls, i);
                app.nav.follow = true;
            }
        }
        _ if app.screen == AppScreen::Match && context(app).layer == 0 => {
            let action = match input {
                S::PassPriority => Some(UiAction::PassPriority),
                S::AttackAll => Some(UiAction::AttackAll),
                S::NoBlocks => Some(UiAction::NoBlocks),
                S::ToggleFullControl => Some(UiAction::ToggleAutoPass),
                S::SelectHandSlot(i) => Some(UiAction::PlayHandCard(i)),
                S::Target => Some(UiAction::AllLegalMoves),
                _ => None,
            };
            if let Some(a) = action {
                app.nav.pending.push(a);
            }
        }
        S::PassPriority if context(app).layer == 0 => {
            if let Some(i) = current {
                app.nav.pending.push(controls[i].action.clone());
            }
        }
        _ => {}
    }
}

pub(super) fn scroll_by(app: &mut GameAppState, delta: f32) {
    sync(app);
    let layer = context(app).layer as usize;
    app.nav.scroll[layer] = (app.nav.scroll[layer] + delta).max(0.0);
    app.nav.follow = false;
}

pub(super) fn saved_scroll(app: &GameAppState, layer: usize) -> ScrollPosition {
    ScrollPosition {
        offset_x: 0.0,
        offset_y: app.nav.scroll[layer],
    }
}

pub(super) fn stick_input(
    app: &mut GameAppState,
    gamepads: &Query<&Gamepad>,
) -> Option<SemanticUiAction> {
    let mut direction = 0i8;
    for gp in gamepads {
        let v = gp.left_stick();
        if v.x.abs().max(v.y.abs()) >= 0.55 {
            direction = if v.x.abs() > v.y.abs() {
                if v.x > 0.0 {
                    2
                } else {
                    1
                }
            } else if v.y > 0.0 {
                3
            } else {
                4
            };
            break;
        }
    }
    if direction == 0 {
        app.nav.stick = 0;
        app.nav.stick_since = None;
        return None;
    }
    let fire = if direction != app.nav.stick {
        app.nav.stick = direction;
        app.nav.stick_since = Some(Instant::now());
        app.nav.stick_repeat = false;
        true
    } else {
        let delay = if app.nav.stick_repeat { 160 } else { 400 };
        if app
            .nav
            .stick_since
            .is_some_and(|t| t.elapsed().as_millis() >= delay)
        {
            app.nav.stick_since = Some(Instant::now());
            app.nav.stick_repeat = true;
            true
        } else {
            false
        }
    };
    if !fire {
        return None;
    }
    app.input_router.mode = InputMode::Gamepad;
    match direction {
        1 => Some(SemanticUiAction::NavigateLeft),
        2 => Some(SemanticUiAction::NavigateRight),
        3 => Some(SemanticUiAction::NavigateUp),
        _ => Some(SemanticUiAction::NavigateDown),
    }
}

pub(super) fn pointer_scroll(
    mut wheel: EventReader<MouseWheel>,
    mut touches: EventReader<TouchInput>,
    mut app: ResMut<GameAppState>,
) {
    for ev in wheel.read() {
        let d = match ev.unit {
            MouseScrollUnit::Line => -ev.y * 40.0,
            MouseScrollUnit::Pixel => -ev.y,
        };
        if d != 0.0 {
            scroll_by(&mut app, d);
        }
    }
    for ev in touches.read() {
        match ev.phase {
            bevy::input::touch::TouchPhase::Started => {
                app.nav.touch = Some((ev.id, ev.position));
            }
            bevy::input::touch::TouchPhase::Moved => {
                if let Some((id, last)) = app.nav.touch {
                    if id == ev.id {
                        let d = last.y - ev.position.y;
                        if d.abs() > 0.0 {
                            scroll_by(&mut app, d);
                        }
                        app.nav.touch = Some((id, ev.position));
                    }
                }
            }
            _ => {
                if app.nav.touch.is_some_and(|(id, _)| id == ev.id) {
                    app.nav.touch = None;
                }
            }
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct FocusRender<'w, 's> {
    commands: Commands<'w, 's>,
    highlights: Query<'w, 's, Entity, With<FocusHighlight>>,
    fixed: Query<'w, 's, (), With<board::Command>>,
    areas: Query<
        'w,
        's,
        (
            Entity,
            &'static ScrollArea,
            &'static mut ScrollPosition,
            &'static ComputedNode,
            &'static GlobalTransform,
        ),
    >,
    nodes: Query<'w, 's, &'static mut Node>,
}

pub(super) fn render_focus(tree: UiTree, mut render: FocusRender, mut app: ResMut<GameAppState>) {
    let controls = tree.controls(&app);
    let idx = selected(&mut app, &controls);
    let focused = if app.nav.visible {
        idx.map(|i| controls[i].entity)
    } else {
        None
    };
    for e in &render.highlights {
        if Some(e) != focused {
            render
                .commands
                .entity(e)
                .remove::<(FocusHighlight, Outline)>();
        }
    }
    if let Some(e) = focused {
        if !render.highlights.contains(e) {
            render.commands.entity(e).insert((
                FocusHighlight,
                Outline::new(Val::Px(3.0), Val::Px(1.0), Color::srgb(0.30, 0.90, 1.0)),
            ));
        }
    }

    let layer = context(&app).layer as usize;
    for (entity, area, mut scroll, computed, global) in &mut render.areas {
        if let Ok(children) = tree.children.get(entity) {
            for child in children.iter() {
                if let Ok(mut node) = render.nodes.get_mut(*child) {
                    if node.flex_shrink != 0.0 && node.position_type != PositionType::Absolute {
                        node.flex_shrink = 0.0;
                    }
                }
            }
        }
        // Layout clamps the component when content shrinks.
        if computed.size() != Vec2::ZERO {
            if let Some(previous) = app.nav.applied_scroll.get(&entity).copied() {
                if (scroll.offset_y - previous).abs() > 0.01
                    && (app.nav.scroll[area.0] - previous).abs() <= 0.01
                {
                    // The layout system clamped the offset to the available content.
                    app.nav.scroll[area.0] = scroll.offset_y;
                }
            }
            if area.0 == layer && app.nav.follow && app.nav.visible {
                if focused.is_some_and(|e| render.fixed.contains(e)) {
                    app.nav.follow = false;
                } else if let Some(rect) = idx.and_then(|i| controls[i].rect) {
                    let center = global.translation().truncate();
                    let top = center.y - computed.size().y / 2.0;
                    let bottom = center.y + computed.size().y / 2.0;
                    let scale = computed.inverse_scale_factor();
                    let margin = 8.0;
                    let mut delta = 0.0;
                    if rect.min.y < top + margin {
                        delta = rect.min.y - top - margin;
                    } else if rect.max.y > bottom - margin {
                        delta = (rect.max.y - bottom + margin).min(rect.min.y - top - margin);
                    }
                    app.nav.scroll[layer] = (app.nav.scroll[layer] + delta * scale).max(0.0);
                    app.nav.follow = false;
                }
            }
            if scroll.offset_y > app.nav.scroll[area.0] + 0.01
                || scroll.offset_y < app.nav.scroll[area.0] - 0.01
            {
                scroll.offset_y = app.nav.scroll[area.0];
            }
            let value = scroll.offset_y;
            app.nav.applied_scroll.insert(entity, value);
        }
    }
    let live: HashSet<Entity> = render.areas.iter().map(|a| a.0).collect();
    app.nav.applied_scroll.retain(|e, _| live.contains(e));
}
