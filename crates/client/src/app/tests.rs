use super::*;
use fcg_core::state::{Permanent, Phase};

fn harness() -> App {
    let mut state = GameAppState::new(DeviceFormFactor::DesktopWindow, 1280, 800);
    state.tutorial_open = false;
    state.profile.tutorial_seen = true;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_event::<AppExit>()
        .insert_resource(state)
        .add_systems(
            Update,
            (
                handle_keyboard_and_gamepad_input,
                handle_ui_button_clicks,
                rebuild_ui_when_dirty,
                navigation::render_focus,
            )
                .chain(),
        );
    app.update();
    app
}

fn st(app: &mut App) -> Mut<'_, GameAppState> {
    app.world_mut().resource_mut::<GameAppState>()
}

fn refresh(app: &mut App) {
    st(app).dirty = true;
    app.update();
}

fn key(app: &mut App, k: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(k);
    app.update();
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.release(k);
    keys.clear();
}

fn pad(app: &mut App, button: GamepadButton) {
    let entity = app.world_mut().spawn(Gamepad::default()).id();
    app.world_mut()
        .get_mut::<Gamepad>(entity)
        .unwrap()
        .digital_mut()
        .press(button);
    app.update();
    app.world_mut().despawn(entity);
}

fn key_of(action: &UiAction) -> String {
    format!("{:?}#0", action)
}

fn focused(app: &App) -> Option<String> {
    app.world().resource::<GameAppState>().nav.key.clone()
}

fn actions(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut q = world.query::<&UiAction>();
    q.iter(world).map(key_of).collect()
}

fn entity_for(app: &mut App, action: &UiAction) -> Entity {
    let wanted = key_of(action);
    let world = app.world_mut();
    let mut q = world.query::<(Entity, &UiAction)>();
    q.iter(world)
        .find(|(_, a)| key_of(a) == wanted)
        .map(|(e, _)| e)
        .unwrap_or_else(|| panic!("missing control {wanted}"))
}

fn focus(app: &mut App, action: UiAction, gamepad: bool) {
    let wanted = key_of(&action);
    for _ in 0..300 {
        if focused(app).as_deref() == Some(wanted.as_str()) {
            return;
        }
        if gamepad {
            pad(app, GamepadButton::DPadRight);
        } else {
            key(app, KeyCode::ArrowRight);
        }
    }
    panic!("could not focus {wanted}; controls: {:?}", actions(app));
}

fn pointer(app: &mut App, e: Entity) {
    app.world_mut().entity_mut(e).insert(Interaction::Pressed);
    app.update();
}

fn put(app: &mut App, id: &str, owner: PlayerId) -> u64 {
    let mut app = st(app);
    let def = app.db.get(id).unwrap().clone();
    let g = app.match_state.as_mut().unwrap();
    let pid = g.next_permanent_id;
    g.next_permanent_id += 1;
    g.permanents.push(Permanent {
        id: pid,
        card_id: def.id.clone(),
        name: def.name.clone(),
        owner,
        controller: owner,
        card_type: def.card_type,
        factions: def.factions.clone(),
        subtypes: def.subtypes.clone(),
        is_token: false,
        legendary: false,
        base_attack: def.attack.unwrap_or(0),
        base_health: def.health.unwrap_or(0),
        keywords: def.keywords.clone(),
        damage: 0,
        tapped: false,
        summoning_sick: false,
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
    pid
}

fn start(app: &mut App, actor: PlayerId) {
    let mut a = st(app);
    a.start_ai_match(MatchMode::QuickAi(Difficulty::Easy), None);
    let g = a.match_state.as_mut().unwrap();
    g.permanents.clear();
    g.priority_player = actor;
    g.active_player = actor;
    g.phase = Phase::FirstBuild;
    g.player_mut(actor).essence.verdant = 10;
}

fn sync_guest(app: &mut App) {
    let mut a = st(app);
    let view = fcg_net::PlayerView::from_state_with_actions(
        &a.db,
        a.match_state.as_ref().unwrap(),
        PlayerId::P1,
    );
    let wire = serde_json::to_string(&view).unwrap();
    a.lan.guest_view = Some(serde_json::from_str(&wire).unwrap());
    a.match_mode = MatchMode::LanGuest;
}

#[test]
fn how_to_play_is_reachable_with_keyboard_and_controller() {
    for gamepad in [false, true] {
        let mut app = harness();
        focus(&mut app, UiAction::OpenTutorial, gamepad);
        let e = entity_for(&mut app, &UiAction::OpenTutorial);
        assert!(app.world().get::<navigation::FocusHighlight>(e).is_some());
        if gamepad {
            pad(&mut app, GamepadButton::South);
        } else {
            key(&mut app, KeyCode::Enter);
        }
        assert!(app.world().resource::<GameAppState>().tutorial_open);
        assert_eq!(focused(&app), Some(key_of(&UiAction::TutorialNext)));
        focus(&mut app, UiAction::TutorialToggleDeep, gamepad);
        if gamepad {
            pad(&mut app, GamepadButton::South);
        } else {
            key(&mut app, KeyCode::Enter);
        }
        assert!(app.world().resource::<GameAppState>().show_deep_hint);
        if gamepad {
            pad(&mut app, GamepadButton::East);
        } else {
            key(&mut app, KeyCode::Escape);
        }
        assert!(!app.world().resource::<GameAppState>().tutorial_open);
        assert_eq!(focused(&app), Some(key_of(&UiAction::OpenTutorial)));
    }
}

#[test]
fn lan_guest_picker_only_offers_host_legal_targets() {
    let mut app = harness();
    start(&mut app, PlayerId::P1);
    let friendly = put(&mut app, "0001", PlayerId::P1);
    let enemy1 = put(&mut app, "0001", PlayerId::P0);
    let enemy2 = put(&mut app, "0001", PlayerId::P0);
    let land = put(&mut app, "0005", PlayerId::P0);
    {
        let mut a = st(&mut app);
        a.match_state
            .as_mut()
            .unwrap()
            .player_mut(PlayerId::P1)
            .hand = vec!["0201".into(), "0201".into()];
    }
    sync_guest(&mut app);
    refresh(&mut app);

    // Use the duplicate copy in hand as well.
    let e = entity_for(&mut app, &UiAction::PlayHandCard(1));
    pointer(&mut app, e);
    {
        let a = app.world().resource::<GameAppState>();
        let picker = a.picker.as_ref().expect("guest picker");
        let targets: Vec<u64> = picker.options.iter().filter_map(|o| o.permanent).collect();
        assert_eq!(targets, vec![enemy1, enemy2]);
        assert_eq!(picker.options.len(), 2);
        assert!(!targets.contains(&friendly));
        assert!(!targets.contains(&land));
        let g = a.match_state.as_ref().unwrap();
        for o in &picker.options {
            assert!(g.validate_action(&a.db, &o.action).is_ok());
        }
        let host_view = fcg_net::PlayerView::from_state_with_actions(&a.db, g, PlayerId::P0);
        assert!(host_view.legal_actions.is_empty());
    }

    // A target that left the battlefield cannot be submitted from a stale picker.
    {
        let mut a = st(&mut app);
        a.lan
            .guest_view
            .as_mut()
            .unwrap()
            .legal_actions
            .retain(|x| crate::polish::action_target(x) != Some(&TargetChoice::Permanent(enemy1)));
        picker_choose(&mut a, 0);
        assert_eq!(a.status_banner, "That target is no longer legal.");
    }

    // No priority means no choices.
    {
        let mut a = st(&mut app);
        let g = a.match_state.as_mut().unwrap();
        g.priority_player = PlayerId::P0;
    }
    sync_guest(&mut app);
    let mut a = st(&mut app);
    play_hand_card_at(&mut a, 0);
    assert!(a.picker.is_none());
    assert!(a.lan.guest_view.as_ref().unwrap().legal_actions.is_empty());
}

#[test]
fn duplicate_permanents_select_the_exact_permanent_id() {
    for guest in [false, true] {
        let mut app = harness();
        let actor = if guest { PlayerId::P1 } else { PlayerId::P0 };
        start(&mut app, actor);
        let first = put(&mut app, "0032", actor);
        let second = put(&mut app, "0032", actor);
        let other = if actor == PlayerId::P0 {
            PlayerId::P1
        } else {
            PlayerId::P0
        };
        let enemy = put(&mut app, "0032", other);
        if guest {
            sync_guest(&mut app);
        }
        refresh(&mut app);
        let e1 = entity_for(&mut app, &UiAction::PermanentClicked(first));
        let e2 = entity_for(&mut app, &UiAction::PermanentClicked(second));
        let e3 = entity_for(&mut app, &UiAction::PermanentClicked(enemy));
        assert_ne!(e1, e2);
        assert_ne!(e2, e3);

        pointer(&mut app, e2);
        {
            let a = app.world().resource::<GameAppState>();
            let p = a.picker.as_ref().expect("ability picker");
            assert!(!p.options.is_empty());
            for o in &p.options {
                assert!(matches!(
                    o.action,
                    Action::ActivateAbility { permanent_id, .. } if permanent_id == second
                ));
            }
        }
        key(&mut app, KeyCode::Escape);

        focus(&mut app, UiAction::PermanentClicked(first), true);
        pad(&mut app, GamepadButton::South);
        let a = app.world().resource::<GameAppState>();
        let p = a.picker.as_ref().expect("controller ability picker");
        assert!(p.options.iter().all(|o| matches!(
            o.action,
            Action::ActivateAbility { permanent_id, .. } if permanent_id == first
        )));

        // Choosing a battlefield tile while targeting picks that exact copy.
        let chosen = p
            .options
            .iter()
            .find(|o| o.permanent == Some(second))
            .expect("second copy is a target")
            .clone();
        assert!(chosen.label.contains(&format!("[#{second}]")));
        let mut a = st(&mut app);
        permanent_clicked(&mut a, second);
        assert!(a.picker.is_none());
        if !guest {
            let g = a.match_state.as_ref().unwrap();
            assert!(g.permanent(first).unwrap().tapped);
            assert!(!g.permanent(second).unwrap().tapped);
            assert_eq!(g.log.last().unwrap().action, chosen.action);
        }
    }
}

#[test]
fn battlefield_renders_tokens_and_more_than_eight_permanents() {
    let mut app = harness();
    start(&mut app, PlayerId::P0);
    let mut ids = Vec::new();
    for _ in 0..10 {
        ids.push(put(&mut app, "0001", PlayerId::P0));
    }
    {
        let mut a = st(&mut app);
        let p = a
            .match_state
            .as_mut()
            .unwrap()
            .permanent_mut(*ids.last().unwrap())
            .unwrap();
        p.card_id.clear();
        p.is_token = true;
        p.name = "Token".into();
    }
    refresh(&mut app);
    for id in ids {
        entity_for(&mut app, &UiAction::PermanentClicked(id));
    }
}

#[test]
fn every_rendered_control_on_every_screen_is_reachable_without_a_pointer() {
    let mut app = harness();
    start(&mut app, PlayerId::P0);
    put(&mut app, "0032", PlayerId::P0);
    put(&mut app, "0001", PlayerId::P1);
    {
        let mut a = st(&mut app);
        let base = a.profile.collection.owned[0].clone();
        for i in 0..25 {
            let mut c = base.clone();
            c.serial = format!("test-serial-{i}");
            a.profile.collection.owned.push(c);
        }
        a.booster_ui.last_opened_cards = vec![base];
        a.lan.is_host = true;
        a.lan.handshake_ok = true;
    }

    let screens = [
        AppScreen::MainMenu,
        AppScreen::Campaign,
        AppScreen::CollectionDeckBuilder,
        AppScreen::BoosterOpening,
        AppScreen::LanLobby,
        AppScreen::LanTrade,
        AppScreen::Credits,
        AppScreen::Match,
        AppScreen::VictorySummary,
    ];
    for screen in screens {
        {
            let mut a = st(&mut app);
            a.screen = screen;
        }
        if screen == AppScreen::VictorySummary {
            continue;
        }
        refresh(&mut app);
        assert_all_reachable(&mut app, screen);
    }

    // Victory screen and both modal overlays.
    {
        let mut a = st(&mut app);
        a.screen = AppScreen::MainMenu;
    }
    finish_summary(&mut app);
    refresh(&mut app);
    assert_all_reachable(&mut app, AppScreen::VictorySummary);

    start(&mut app, PlayerId::P0);
    open_all_legal_moves(&mut st(&mut app));
    refresh(&mut app);
    assert!(app.world().resource::<GameAppState>().picker.is_some());
    assert_all_reachable(&mut app, AppScreen::Match);

    st(&mut app).tutorial_open = true;
    refresh(&mut app);
    assert_all_reachable(&mut app, AppScreen::Match);
}

fn assert_all_reachable(app: &mut App, screen: AppScreen) {
    let world = app.world_mut();
    let rendered: Vec<(Entity, UiAction)> = {
        let mut q = world.query::<(Entity, &Button, Option<&UiAction>)>();
        q.iter(world)
            .map(|(e, _, a)| {
                (
                    e,
                    a.unwrap_or_else(|| panic!("button without action on {screen:?}"))
                        .clone(),
                )
            })
            .collect()
    };
    let expected: HashSet<String> = {
        let a = app.world().resource::<GameAppState>();
        let mut counts: HashMap<String, usize> = HashMap::new();
        // Count duplicate actions per base action; collect enough unique keys below.
        let mut out = HashSet::new();
        for (_, action) in &rendered {
            if navigation::allowed(a, action) {
                let base = format!("{:?}", action);
                let n = counts.entry(base.clone()).or_insert(0);
                out.insert(format!("{}#{}", base, n));
                *n += 1;
            }
        }
        out
    };
    assert!(!expected.is_empty(), "no controls rendered on {screen:?}");
    let mut seen = HashSet::new();
    pad(app, GamepadButton::DPadRight);
    for _ in 0..expected.len() + 1 {
        if let Some(k) = focused(app) {
            seen.insert(k);
        }
        key(app, KeyCode::ArrowRight);
    }
    assert_eq!(
        seen, expected,
        "controller/keyboard did not reach every control on {screen:?}"
    );
}

fn finish_summary(app: &mut App) {
    let mut a = st(app);
    let a = &mut *a;
    let g = a.match_state.as_mut().unwrap();
    g.result = Some(fcg_core::state::GameResult::Winner(PlayerId::P0));
    let prog = ProgressionSnapshot {
        xp_earned: 0,
        level_before: 1,
        level_after: 1,
        xp_in_level: 0,
        xp_for_next_level: 100,
        booster_timer_secs: 0,
        booster_target_secs: 1800,
    };
    let stats = MatchStats::compute(
        &a.db,
        a.match_state.as_ref().unwrap(),
        PlayerId::P0,
        60,
        prog,
    );
    a.victory_state = Some(VictoryScreenState::new(
        stats,
        Difficulty::Easy,
        MatchMode::QuickAi(Difficulty::Easy),
    ));
    a.screen = AppScreen::VictorySummary;
}

#[test]
fn controller_and_keyboard_activate_existing_screen_controls() {
    let mut app = harness();
    focus(&mut app, UiAction::AdjustMaster(-0.1), true);
    let before = app
        .world()
        .resource::<GameAppState>()
        .audio_settings
        .master_volume;
    pad(&mut app, GamepadButton::South);
    assert!(
        app.world()
            .resource::<GameAppState>()
            .audio_settings
            .master_volume
            < before
    );

    focus(&mut app, UiAction::OpenCollection, false);
    key(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world().resource::<GameAppState>().screen,
        AppScreen::CollectionDeckBuilder
    );
    let owned = app
        .world()
        .resource::<GameAppState>()
        .collection_ui
        .owned_only;
    focus(&mut app, UiAction::ToggleOwnedOnly, false);
    key(&mut app, KeyCode::Enter);
    assert_ne!(
        app.world()
            .resource::<GameAppState>()
            .collection_ui
            .owned_only,
        owned
    );

    pad(&mut app, GamepadButton::East);
    assert_eq!(
        app.world().resource::<GameAppState>().screen,
        AppScreen::MainMenu
    );

    start(&mut app, PlayerId::P0);
    st(&mut app)
        .match_state
        .as_mut()
        .unwrap()
        .player_mut(PlayerId::P0)
        .hand = vec!["0005".into(), "0001".into()];
    refresh(&mut app);
    focus(&mut app, UiAction::PlayHandCard(1), true);
    pad(&mut app, GamepadButton::North);
    assert_eq!(
        app.world()
            .resource::<GameAppState>()
            .hovered_card
            .as_deref(),
        Some("0001")
    );
    pad(&mut app, GamepadButton::East);
    assert!(app
        .world()
        .resource::<GameAppState>()
        .hovered_card
        .is_none());

    // Number keys and the all-moves menu expose discarding.
    st(&mut app).match_state.as_mut().unwrap().phase = Phase::CloseDiscard;
    refresh(&mut app);
    focus(&mut app, UiAction::AllLegalMoves, false);
    key(&mut app, KeyCode::Enter);
    let a = app.world().resource::<GameAppState>();
    assert!(a
        .picker
        .as_ref()
        .unwrap()
        .options
        .iter()
        .all(|o| matches!(o.action, Action::DiscardCard { .. })));
}

#[test]
fn trade_pagination_exposes_every_owned_card() {
    let mut app = harness();
    {
        let mut a = st(&mut app);
        let base = a.profile.collection.owned[0].clone();
        let mut c = base.clone();
        for i in 0..40 {
            c.serial = format!("trade-test-{i}");
            a.profile.collection.owned.push(c.clone());
        }
        a.screen = AppScreen::LanTrade;
    }
    refresh(&mut app);
    let mut seen = HashSet::new();
    loop {
        {
            let world = app.world_mut();
            let mut q = world.query::<&UiAction>();
            for a in q.iter(world) {
                if let UiAction::TradeToggleOffer(s) = a {
                    seen.insert(s.clone());
                }
            }
        }
        if seen.len()
            == app
                .world()
                .resource::<GameAppState>()
                .profile
                .collection
                .owned
                .len()
        {
            break;
        }
        let page = app.world().resource::<GameAppState>().trade_page;
        focus(&mut app, UiAction::TradePage(1), true);
        pad(&mut app, GamepadButton::South);
        assert!(app.world().resource::<GameAppState>().trade_page > page);
    }
}
