use super::*;
use fcg_core::state::{Permanent, Phase};

pub(super) fn harness() -> App {
    let mut state = GameAppState::new(DeviceFormFactor::DesktopWindow, 1280, 800);
    state.tutorial_open = false;
    state.profile.tutorial_seen = true;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_resource::<theater::Art>()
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

pub(super) fn st(app: &mut App) -> Mut<'_, GameAppState> {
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

pub(super) fn pad(app: &mut App, button: GamepadButton) {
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

pub(super) fn focus(app: &mut App, action: UiAction, gamepad: bool) {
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
fn combat_sounds_follow_the_actual_attackers_and_blockers_even_without_motion() {
    let mut game = harness();
    start(&mut game, PlayerId::P0);
    let orc = put(&mut game, "0001", PlayerId::P0);
    let troll = put(&mut game, "0014", PlayerId::P0);
    let defender = put(&mut game, "0002", PlayerId::P1);
    let mut app = st(&mut game);
    app.reduced_motion = true;
    app.pending_sfx.clear();
    app.match_state.as_mut().unwrap().events = vec![
        GameEvent::CombatDeclared {
            attackers: vec![orc, troll],
            blockers: vec![],
        },
        GameEvent::CombatDeclared {
            attackers: vec![orc, troll],
            blockers: vec![(defender, orc)],
        },
    ];
    app.drain_engine_events();
    assert_eq!(app.pending_sfx, ["attack_ember", "attack_frost", "block"]);
    assert!(!app.cinema.busy());
}

#[test]
fn spell_damage_sounds_once_and_independent_life_loss_is_preserved() {
    let mut game = harness();
    start(&mut game, PlayerId::P0);
    let mut app = st(&mut game);
    app.reduced_motion = true;
    app.pending_sfx.clear();
    app.match_state.as_mut().unwrap().events = vec![
        GameEvent::StackPushed {
            controller: PlayerId::P0,
            card_id: "0004".into(),
        },
        GameEvent::DamageDealt {
            target_player: Some(PlayerId::P1),
            target_permanent: None,
            amount: 3,
            is_combat: false,
        },
        GameEvent::LifeChanged {
            player: PlayerId::P1,
            delta: -3,
            new_life: 17,
        },
        GameEvent::LifeChanged {
            player: PlayerId::P0,
            delta: -1,
            new_life: 19,
        },
    ];
    app.drain_engine_events();
    assert_eq!(
        app.pending_sfx,
        ["cast_verdant", "damage_spell", "life_loss"]
    );
}

#[test]
fn opening_a_booster_plays_the_seal_once_and_only_on_success() {
    let mut game = harness();
    {
        let mut app = st(&mut game);
        app.profile.play_timer.pending_boosters = 1;
        app.screen = AppScreen::BoosterOpening;
    }
    refresh(&mut game);
    for _ in 0..2 {
        let open = entity_for(&mut game, &UiAction::CrackBoosterPack);
        pointer(&mut game, open);
    }
    let app = st(&mut game);
    assert_eq!(app.booster_ui.last_opened_cards.len(), 14);
    assert_eq!(
        app.pending_sfx
            .iter()
            .filter(|s| *s == "booster_open")
            .count(),
        1
    );
    assert!(!app.pending_sfx.iter().any(|s| s == "victory_fanfare"));
}

fn android(code: u32) -> KeyCode {
    use bevy::input::keyboard::NativeKeyCode;
    KeyCode::Unidentified(NativeKeyCode::Android(code))
}

#[test]
fn pass_opens_a_required_discard_without_choosing_a_card() {
    let mut app = harness();
    start(&mut app, PlayerId::P0);
    {
        let mut a = st(&mut app);
        let g = a.match_state.as_mut().unwrap();
        g.phase = Phase::CloseDiscard;
        g.players[0].hand = vec!["0001".to_owned(); 8];
    }
    refresh(&mut app);
    key(&mut app, KeyCode::Space);
    let a = st(&mut app);
    let choices = &a.picker.as_ref().unwrap().options;
    assert!(!choices.is_empty());
    assert!(choices
        .iter()
        .all(|o| matches!(o.action, Action::DiscardCard { .. })));
    assert_eq!(a.match_state.as_ref().unwrap().players[0].hand.len(), 8);
}

#[test]
fn android_back_during_a_pass_tap_keeps_the_match_and_passes_once() {
    let mut app = harness();
    st(&mut app).form_factor = DeviceFormFactor::Handheld;
    start(&mut app, PlayerId::P0);
    refresh(&mut app);

    let pass = entity_for(&mut app, &UiAction::PassPriority);
    app.world_mut()
        .entity_mut(pass)
        .insert(Interaction::Pressed);
    key(&mut app, android(4));
    assert_eq!(st(&mut app).screen, AppScreen::Match);
    // With no attackers, a single pass advances FirstBuild to SecondBuild.
    assert_eq!(
        st(&mut app).match_state.as_ref().unwrap().phase,
        Phase::SecondBuild
    );
}

#[test]
fn handheld_back_closes_the_picker_then_focuses_menu_without_activating_it() {
    let mut app = harness();
    st(&mut app).form_factor = DeviceFormFactor::Handheld;
    start(&mut app, PlayerId::P0);
    refresh(&mut app);
    key(&mut app, KeyCode::KeyL);
    assert!(st(&mut app).picker.is_some());
    key(&mut app, android(4));
    assert!(st(&mut app).picker.is_none());
    for _ in 0..2 {
        key(&mut app, android(4));
        assert_eq!(st(&mut app).screen, AppScreen::Match);
        assert_eq!(focused(&app), Some(key_of(&UiAction::BackToMenu)));
    }
    key(&mut app, KeyCode::Enter);
    assert_eq!(st(&mut app).match_menu, Some(console::MatchMenu::Options));
}

#[test]
fn controller_b_and_tv_remote_back_cannot_abandon_a_match() {
    for (device, code) in [
        (DeviceFormFactor::Handheld, 97),
        (DeviceFormFactor::AndroidTv, 4),
    ] {
        let mut app = harness();
        st(&mut app).form_factor = device;
        start(&mut app, PlayerId::P0);
        refresh(&mut app);
        key(&mut app, android(code));
        assert_eq!(st(&mut app).screen, AppScreen::Match);
        assert_eq!(st(&mut app).match_menu, Some(console::MatchMenu::Options));
        key(&mut app, android(code));
        assert!(st(&mut app).match_menu.is_none());
        assert_eq!(st(&mut app).screen, AppScreen::Match);
    }
}

#[test]
fn android_remote_and_gamepad_can_open_and_close_the_tutorial_without_gilrs() {
    let mut app = harness();
    focus(&mut app, UiAction::OpenTutorial, false);
    for (select, back) in [(23, 4), (96, 97)] {
        key(&mut app, android(select));
        assert!(st(&mut app).tutorial_open);
        assert_eq!(st(&mut app).input_router.mode, InputMode::Gamepad);
        key(&mut app, android(back));
        assert!(!st(&mut app).tutorial_open);
        assert_eq!(focused(&app), Some(key_of(&UiAction::OpenTutorial)));
    }
    assert_eq!(android_button(KeyCode::ArrowUp), None);
    assert_eq!(android_button(android(24)), None); // Volume up
    assert_eq!(android_button(android(100)), Some(FcgGamepadButton::North));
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
fn every_rendered_control_on_every_screen_is_reachable_with_only_a_gamepad() {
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

    // Connect before enumerating the dashboard (different tile layout).
    pad(&mut app, GamepadButton::DPadRight);
    let screens = [
        AppScreen::MainMenu,
        AppScreen::Quests,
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
    // Focus updates the detail panel. Start the forward traversal on the
    // final tile so that the exact card-specific controls we count below
    // are the ones encountered before moving to another card.
    if screen == AppScreen::CollectionDeckBuilder {
        for _ in 0..actions(app).len() {
            pad(app, GamepadButton::DPadLeft);
            if focused(app).is_some_and(|k| k.starts_with("SelectCard(")) {
                break;
            }
        }
        assert_eq!(
            focused(app),
            Some(key_of(&UiAction::SelectCard(
                st(app).collection_ui.selected_card_id.clone()
            )))
        );
    }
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
        pad(app, GamepadButton::DPadRight);
    }
    assert_eq!(
        seen, expected,
        "gamepad did not reach every control on {screen:?}"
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
    focus(&mut app, UiAction::ToggleSettings, true);
    pad(&mut app, GamepadButton::South);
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

    if st(&mut app).show_settings {
        key(&mut app, KeyCode::Escape);
    }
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

fn lan_pair() -> (GameAppState, GameAppState) {
    let mut host = GameAppState::new(DeviceFormFactor::DesktopWindow, 1280, 800);
    let mut guest = GameAppState::new(DeviceFormFactor::DesktopWindow, 1280, 800);
    for (player, seed) in [(&mut host, 711), (&mut guest, 712)] {
        player.profile = PlayerProfile::new_fresh_install(&player.db, seed);
        player.screen = AppScreen::LanLobby;
        player.lan.discovery = None;
    }
    connect_players(&mut host, &mut guest);
    assert_eq!(
        guest.lan.peer_device_id.as_ref(),
        Some(&host.profile.device_id)
    );
    assert_eq!(
        host.lan.peer_device_id.as_ref(),
        Some(&guest.profile.device_id)
    );
    assert_eq!(host.screen, AppScreen::LanLobby);
    assert_eq!(guest.screen, AppScreen::LanLobby);
    (host, guest)
}

fn connect_players(host: &mut GameAppState, guest: &mut GameAppState) {
    let listener =
        fcg_net::transport::LanHostListener::bind(0, host.lan.local_version.clone()).unwrap();
    let port = listener.local_port;
    host.lan.host_listener = Some(listener);
    host.lan.is_host = true;
    guest
        .lan
        .join_ip("127.0.0.1", port, &guest.profile)
        .unwrap();
    poll_until(host, |p| p.lan.handshake_ok);
    poll_until(guest, |p| p.lan.handshake_ok);
}

fn poll_until(player: &mut GameAppState, ready: impl Fn(&GameAppState) -> bool) {
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !ready(player) {
        player.poll_lan();
        assert!(
            Instant::now() < deadline,
            "LAN timeout on {:?}: {} {}",
            player.screen,
            player.lan_ui.status_banner,
            player.trade_ui.status_message
        );
        std::thread::yield_now();
    }
}

#[test]
fn lan_duel_requires_acceptance_rejects_stale_actions_and_rewards_guest() {
    let (mut host, mut guest) = lan_pair();
    host.invite_or_join_duel();
    poll_until(&mut guest, |p| p.lan.duel_invited);
    assert!(host.match_state.is_none());
    assert!(guest.lan.guest_view.is_none());
    guest.invite_or_join_duel();
    poll_until(&mut host, |p| p.screen == AppScreen::Match);
    poll_until(&mut guest, |p| p.lan.guest_view.is_some());
    let view = guest.lan.guest_view.as_ref().unwrap();
    assert_eq!(
        view.my_hand,
        host.match_state.as_ref().unwrap().player(PlayerId::P1).hand
    );
    let seq = view.last_seq;
    guest
        .lan
        .send(&NetMessage::SubmitAction {
            expected_seq: seq + 1,
            action: Action::Concede,
        })
        .unwrap();
    host.dirty = false;
    poll_until(&mut host, |p| p.dirty);
    poll_until(&mut guest, |p| p.status_banner.contains("board changed"));
    assert_eq!(host.match_state.as_ref().unwrap().log.len() as u64, seq);
    assert!(host.match_state.as_ref().unwrap().result.is_none());

    let state = host.match_state.as_mut().unwrap();
    state.priority_player = PlayerId::P0;
    apply_local_player_action(&mut host, Action::Concede);
    poll_until(&mut guest, |p| p.screen == AppScreen::VictorySummary);
    assert_eq!(host.screen, AppScreen::VictorySummary);
    let stats = &guest.victory_state.as_ref().unwrap().stats;
    assert_eq!(stats.outcome, MatchOutcome::Victory);
    assert_eq!(stats.xp_earned, XpActivity::LocalMultiplayerWin.xp_amount());
    assert_eq!(guest.profile.progress.total_xp, stats.xp_earned as u64);
    assert!(guest.match_state.is_none());
    assert_eq!(
        guest
            .pending_sfx
            .iter()
            .filter(|s| *s == "victory_fanfare")
            .count(),
        1
    );
    assert_eq!(
        host.pending_sfx
            .iter()
            .filter(|s| *s == "defeat_sting")
            .count(),
        1
    );
    assert!(!host.pending_sfx.iter().any(|s| s == "victory_fanfare"));
}

#[test]
fn lan_trade_simultaneous_confirm_and_replay_protection() {
    let (mut host, mut guest) = lan_pair();
    host.open_trade();
    poll_until(&mut guest, |p| p.screen == AppScreen::LanTrade);
    let id = host.trade_ui.trade_id.clone();
    assert_eq!(guest.trade_ui.trade_id, id);
    let host_serial = host.profile.collection.owned[0].serial.clone();
    let guest_serial = guest.profile.collection.owned[0].serial.clone();
    host.toggle_trade_offer(host_serial.clone());
    guest.toggle_trade_offer(guest_serial.clone());
    poll_until(&mut host, |p| !p.trade_ui.peer_offer_cards.is_empty());
    poll_until(&mut guest, |p| !p.trade_ui.peer_offer_cards.is_empty());
    host.lock_offer();
    guest.lock_offer();
    poll_until(&mut host, |p| p.trade_ui.peer_locked);
    poll_until(&mut guest, |p| p.trade_ui.peer_locked);
    host.confirm_trade();
    guest.confirm_trade();
    poll_until(&mut host, |p| p.screen == AppScreen::LanLobby);
    poll_until(&mut guest, |p| p.screen == AppScreen::LanLobby);
    for (player, received, sent) in [
        (&host, &guest_serial, &host_serial),
        (&guest, &host_serial, &guest_serial),
    ] {
        assert!(player
            .profile
            .collection
            .owned
            .iter()
            .any(|c| &c.serial == received));
        assert!(!player
            .profile
            .collection
            .owned
            .iter()
            .any(|c| &c.serial == sent));
        assert_eq!(player.profile.trade_ledger.entries.len(), 1);
        assert_eq!(player.profile.trade_ledger.entries[0].trade_id, id);
        assert_eq!(
            player
                .pending_sfx
                .iter()
                .filter(|s| *s == "trade_complete")
                .count(),
            1
        );
        assert!(!player.pending_sfx.iter().any(|s| s == "victory_fanfare"));
    }

    host.open_trade();
    poll_until(&mut guest, |p| p.screen == AppScreen::LanTrade);
    host.lan
        .send(&NetMessage::TradeCommit { trade_id: id })
        .unwrap();
    host.lock_offer();
    poll_until(&mut guest, |p| p.trade_ui.peer_locked);
    assert_eq!(guest.profile.trade_ledger.entries.len(), 1);
    guest.toggle_trade_offer(host_serial);
    poll_until(&mut host, |p| !p.trade_ui.my_locked);
    assert!(!guest.trade_ui.peer_locked);
    guest.abort_trade("Cancelled".into());
    poll_until(&mut host, |p| p.screen == AppScreen::LanLobby);
    assert_eq!(host.lan_ui.status_banner, "Cancelled");
    assert_eq!(host.profile.trade_ledger.entries.len(), 1);
}

#[test]
fn lan_trade_recovers_the_hosts_saved_decision_after_disconnect() {
    for commit in [false, true] {
        let (mut host, mut guest) = lan_pair();
        host.open_trade();
        poll_until(&mut guest, |p| p.screen == AppScreen::LanTrade);
        let serial = guest.profile.collection.owned[0].serial.clone();
        guest.toggle_trade_offer(serial.clone());
        poll_until(&mut host, |p| !p.trade_ui.peer_offer_cards.is_empty());
        host.lock_offer();
        guest.lock_offer();
        poll_until(&mut host, |p| p.trade_ui.peer_locked);
        poll_until(&mut guest, |p| p.trade_ui.peer_locked);
        guest.confirm_trade();
        poll_until(&mut host, |p| p.trade_ui.peer_confirmed);
        assert!(guest.profile.pending_lan_trade.is_some());
        if commit {
            host.confirm_trade();
            assert_eq!(host.screen, AppScreen::LanLobby);
        }
        // Drop both sockets before the guest can read the decision. Reload the
        // profiles and reconnect over a new socket, even with the roles reversed.
        for player in [&mut host, &mut guest] {
            player.leave_lan("Disconnected".into());
            player.profile =
                serde_json::from_slice(&serde_json::to_vec(&player.profile).unwrap()).unwrap();
        }
        guest.lan.is_host = true;
        guest.lan.handshake_ok = true;
        guest.open_trade();
        assert!(guest
            .lan_ui
            .status_banner
            .contains("previous trading partner"));
        guest.lan.disconnect();
        connect_players(&mut guest, &mut host);
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        while guest.profile.pending_lan_trade.is_some() {
            host.poll_lan();
            guest.poll_lan();
            assert!(Instant::now() < deadline, "Trade did not recover");
            std::thread::yield_now();
        }
        assert_eq!(
            guest
                .profile
                .collection
                .owned
                .iter()
                .any(|c| c.serial == serial),
            !commit
        );
        assert_eq!(
            host.profile
                .collection
                .owned
                .iter()
                .any(|c| c.serial == serial),
            commit
        );
        assert_eq!(
            guest.profile.trade_ledger.entries.len(),
            usize::from(commit)
        );
    }
}

#[test]
fn invalid_deck_opens_the_builder_instead_of_lending_cards() {
    let mut app = harness();
    let mut a = st(&mut app);
    a.profile.active_deck.pop();
    a.start_ai_match(MatchMode::QuickAi(Difficulty::Easy), None);
    assert_eq!(a.screen, AppScreen::CollectionDeckBuilder);
    assert!(a.match_state.is_none());
    assert_eq!(a.profile.active_deck.len(), 39);
}

#[test]
fn conceding_before_round_three_does_not_farm_xp_or_booster_time() {
    for priority in [PlayerId::P0, PlayerId::P1] {
        let mut app = harness();
        start(&mut app, priority);
        let mut a = st(&mut app);
        a.profile.play_timer.current_match_secs = 1800;
        apply_local_player_action(&mut a, Action::Concede);
        assert_eq!(a.screen, AppScreen::VictorySummary);
        assert_eq!(
            a.victory_state.as_ref().unwrap().stats.outcome,
            MatchOutcome::Defeat
        );
        assert_eq!(a.profile.progress.total_xp, 0);
        assert_eq!(a.profile.total_pending_boosters(), 0);
        assert_eq!(a.profile.play_timer.current_match_secs, 0);
    }
}

#[test]
fn campaign_decks_and_quest_claims_are_applied_once() {
    let mut app = harness();
    let mut a = st(&mut app);
    a.start_ai_match(
        MatchMode::CampaignBattle {
            chapter: 0,
            battle: 0,
            is_boss: false,
            difficulty: Difficulty::Easy,
        },
        None,
    );
    let mut expected = fcg_ai::build_campaign_opponent_deck(&a.db, 0, false);
    let state = a.match_state.as_mut().unwrap();
    let p = state.player(PlayerId::P1);
    let mut actual = [p.hand.clone(), p.deck.clone()].concat();
    expected.sort();
    actual.sort();
    assert_eq!(actual, expected);
    state.result = Some(fcg_core::state::GameResult::Winner(PlayerId::P0));
    a.profile.quests.refresh();
    a.profile.quests.active = vec![(crate::quests::Goal::Victory, 0)];
    a.finish_match(false);
    a.finish_match(false);
    assert_eq!(a.victory_state.as_ref().unwrap().stats.xp_earned, 150);
    assert_eq!(a.profile.quests.pending_xp, 50);
    a.claim_quests();
    a.claim_quests();
    assert_eq!(a.profile.progress.total_xp, 200);
    assert_eq!(a.profile.progress.level, 2);
    assert_eq!(a.profile.starter_decks.len(), 2);
}

#[test]
fn opponent_draw_does_not_expose_private_card_names() {
    let mut app = harness();
    let mut a = st(&mut app);
    cinematics::enqueue(
        &mut a,
        &GameEvent::CardDrawn {
            player: PlayerId::P1,
            card_id: "0001".into(),
        },
    );
    assert_eq!(a.cinema.last_face(), None);
}

#[test]
fn controller_menus_protect_live_and_solo_matches_and_restore_the_last_card() {
    use console::{MatchMenu, MenuAction};
    use GamepadButton::*;
    for guest in [false, true] {
        let mut app = harness();
        start(&mut app, PlayerId::P0);
        if guest {
            sync_guest(&mut app);
        }
        refresh(&mut app);
        focus(&mut app, UiAction::PlayHandCard(1), true);
        let before = focused(&app);
        pad(&mut app, Start);
        assert_eq!(st(&mut app).match_menu, Some(MatchMenu::Options));
        assert_eq!(
            focused(&app),
            Some(key_of(&UiAction::Menu(MenuAction::Resume)))
        );
        let phase = st(&mut app).match_state.as_ref().unwrap().phase;
        pad(&mut app, West);
        assert_eq!(st(&mut app).match_state.as_ref().unwrap().phase, phase);
        pad(&mut app, South);
        assert_eq!(focused(&app), before);
        for action in [MenuAction::Concede, MenuAction::Leave] {
            pad(&mut app, East);
            focus(&mut app, UiAction::Menu(action), true);
            pad(&mut app, South);
            assert_eq!(
                focused(&app),
                Some(key_of(&UiAction::Menu(MenuAction::Cancel)))
            );
            pad(&mut app, South);
            assert!(st(&mut app).match_menu.is_none());
            assert_eq!(st(&mut app).screen, AppScreen::Match);
        }
        pad(&mut app, East);
        focus(&mut app, UiAction::Menu(MenuAction::Leave), true);
        pad(&mut app, South);
        focus(&mut app, UiAction::Menu(MenuAction::Confirm), true);
        pad(&mut app, South);
        assert_eq!(st(&mut app).screen, AppScreen::MainMenu);
    }
}

#[test]
fn gamepad_bumpers_visit_both_fields_hand_and_pass() {
    use GamepadButton::*;
    let mut app = harness();
    start(&mut app, PlayerId::P0);
    let ally = put(&mut app, "0001", PlayerId::P0);
    let enemy = put(&mut app, "0002", PlayerId::P1);
    refresh(&mut app);
    focus(&mut app, UiAction::PlayHandCard(0), true);
    for target in [
        UiAction::PermanentClicked(ally),
        UiAction::PermanentClicked(enemy),
        UiAction::PassPriority,
        UiAction::PlayHandCard(0),
    ] {
        pad(&mut app, RightTrigger);
        assert_eq!(focused(&app), Some(key_of(&target)));
    }
    pad(&mut app, LeftTrigger);
    assert_eq!(focused(&app), Some(key_of(&UiAction::PassPriority)));
}

#[test]
fn connection_and_disconnect_change_prompts_without_leaving_a_match() {
    let mut app = harness();
    start(&mut app, PlayerId::P0);
    refresh(&mut app);
    let unpadded = st(&mut app).ui_bounds();
    let device = app.world_mut().spawn(Gamepad::default()).id();
    app.update();
    assert!(st(&mut app).controller_mode());
    assert!(st(&mut app).ui_bounds().height() < unpadded.height());
    assert!(st(&mut app).nav.visible);
    let other = app.world_mut().spawn(Gamepad::default()).id();
    app.world_mut().despawn(device);
    app.update();
    assert!(st(&mut app).controller_mode());
    app.world_mut().despawn(other);
    app.update();
    assert!(!st(&mut app).controller_mode());
    assert_eq!(st(&mut app).ui_bounds(), unpadded);
    assert_eq!(st(&mut app).screen, AppScreen::Match);
}

#[test]
fn sticks_respect_deadzone_scroll_and_open_moves_without_playing_a_card() {
    let mut app = harness();
    let id = app.world_mut().spawn(Gamepad::default()).id();
    app.update();
    let before = focused(&app);
    st(&mut app).input_router.bindings.stick_deadzone = 0.65;
    let set = |app: &mut App, axis: GamepadAxis, value: f32| {
        app.world_mut()
            .get_mut::<Gamepad>(id)
            .unwrap()
            .analog_mut()
            .set(axis, value);
    };
    set(&mut app, GamepadAxis::LeftStickX, 0.6);
    app.update();
    assert_eq!(focused(&app), before);
    set(&mut app, GamepadAxis::LeftStickX, 0.9);
    app.update();
    assert_eq!(focused(&app), Some(key_of(&UiAction::OpenCollection)));
    set(&mut app, GamepadAxis::LeftStickX, 0.);
    set(&mut app, GamepadAxis::RightStickY, -1.);
    app.update();
    assert!(navigation::saved_scroll(&st(&mut app), 0).offset_y > 0.);
    assert!(!st(&mut app).nav.inspecting);
    set(&mut app, GamepadAxis::RightStickY, 0.);
    start(&mut app, PlayerId::P0);
    refresh(&mut app);
    pad(&mut app, GamepadButton::LeftThumb);
    assert!(st(&mut app).picker.is_some());
    pad(&mut app, GamepadButton::East);
    assert!(st(&mut app).picker.is_none());
}

#[test]
fn holding_a_direction_repeats_but_holding_select_never_confirms_twice() {
    use bevy::time::TimeUpdateStrategy;
    let mut app = harness();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_millis(100),
    ));
    let id = app.world_mut().spawn(Gamepad::default()).id();
    app.update();
    let button = |app: &mut App, b, down| {
        let mut pad = app.world_mut().get_mut::<Gamepad>(id).unwrap();
        let input = pad.digital_mut();
        input.clear();
        if down {
            input.press(b);
        } else {
            input.release(b);
        }
    };
    button(&mut app, GamepadButton::DPadRight, true);
    app.update();
    let next = focused(&app);
    assert_eq!(next, Some(key_of(&UiAction::OpenCollection)));
    for _ in 0..3 {
        button(&mut app, GamepadButton::DPadRight, true);
        app.update();
        assert_eq!(focused(&app), next);
    }
    app.update();
    assert_ne!(focused(&app), next);
    button(&mut app, GamepadButton::DPadRight, false);
    pad(&mut app, GamepadButton::West);
    button(&mut app, GamepadButton::South, true);
    app.update();
    for _ in 0..8 {
        button(&mut app, GamepadButton::South, true);
        app.update();
    }
    assert_eq!(
        st(&mut app).collection_ui.panel,
        crate::screens::DeckPanel::New
    );
    assert!(st(&mut app).profile.saved_decks.is_empty());
}

/// Build 5 stopped at "Rival's turn / Block" even with Auto enabled
/// and only Pass available. Drive the real client systems for both sides.
fn defending_app(local: PlayerId, blocker: bool) -> App {
    let mut app = harness();
    let enemy = local.opponent();
    start(&mut app, enemy);
    let attacker = put(&mut app, "0001", enemy);
    if blocker {
        put(&mut app, "0001", local);
    }
    {
        let mut a = st(&mut app);
        a.reduced_motion = true;
        a.auto_pass = true;
        a.auto_pass_cooldown = 0.;
        let a = &mut *a;
        let g = a.match_state.as_mut().unwrap();
        g.phase = Phase::BattleDeclareAttackers;
        g.player_mut(enemy).hand.clear();
        g.player_mut(local).hand.clear();
        g.apply_action(
            &a.db,
            Action::DeclareAttackers {
                attackers: vec![attacker],
            },
        )
        .unwrap();
        assert_eq!(g.priority_player, local);
        assert_eq!(g.phase, Phase::BattleDeclareBlockers);
        assert_eq!(g.legal_actions(&a.db) == [Action::PassPriority], !blocker);
    }
    if local == PlayerId::P1 {
        sync_guest(&mut app);
    }
    app
}

#[test]
fn auto_pass_advances_an_unblockable_ai_attack_and_returns_control() {
    let mut app = defending_app(PlayerId::P0, false);
    app.add_systems(Update, step_fx_and_auto_pass);
    app.update();
    let a = st(&mut app);
    let g = a.match_state.as_ref().unwrap();
    assert_eq!(g.phase, Phase::SecondBuild);
    assert_eq!(g.priority_player, PlayerId::P1);
    assert_eq!(g.player(PlayerId::P0).life, 17);
}

#[test]
fn auto_pass_preserves_blocks_replies_discards_and_manual_control() {
    for local in [PlayerId::P0, PlayerId::P1] {
        let mut app = defending_app(local, true);
        let a = st(&mut app);
        assert!(!should_auto_pass(
            &a.db,
            a.match_state.as_ref().unwrap(),
            local,
            true
        ));
        if local == PlayerId::P1 {
            assert!(!a.lan.guest_view.as_ref().unwrap().can_auto_pass());
        }
        let mut app = defending_app(local, false);
        let mut a = st(&mut app);
        let a = &mut *a;
        let g = a.match_state.as_mut().unwrap();
        assert!(!should_auto_pass(&a.db, g, local, false));
        if local == PlayerId::P1 {
            assert!(a.lan.guest_view.as_ref().unwrap().can_auto_pass());
        }
        g.player_mut(local).hand = vec!["0017".into()];
        g.player_mut(local).essence.dawn = 2;
        assert!(g
            .legal_actions(&a.db)
            .iter()
            .any(|action| matches!(action, Action::CastSpell { .. })));
        assert!(!should_auto_pass(&a.db, g, local, true));
        assert!(!fcg_net::PlayerView::from_state_with_actions(&a.db, g, local).can_auto_pass());
        g.phase = Phase::CloseDiscard;
        g.player_mut(local).hand = vec!["0001".into(); 8];
        assert!(!should_auto_pass(&a.db, g, local, true));
        assert!(!fcg_net::PlayerView::from_state_with_actions(&a.db, g, local).can_auto_pass());
    }
}

#[test]
fn ai_rejected_move_recovers_with_a_legal_pass_or_required_discard() {
    let mut app = harness();
    start(&mut app, PlayerId::P1);
    let mut a = st(&mut app);
    let a = &mut *a;
    let game = a.match_state.as_mut().unwrap();
    let invalid = Action::PlayLand { hand_index: 500 };
    apply_ai_move(&a.db, game, invalid);
    assert_eq!(game.phase, Phase::SecondBuild);
    game.phase = Phase::CloseDiscard;
    game.player_mut(PlayerId::P1).hand = vec!["0001".into(); 8];
    apply_ai_move(&a.db, game, Action::PassPriority);
    assert_eq!(game.priority_player, PlayerId::P0);
    assert_eq!(game.player(PlayerId::P1).hand.len(), 7);
}

#[test]
fn ai_play_continues_after_forced_defense_in_repeated_desktop_and_phone_games() {
    use bevy::time::TimeUpdateStrategy;
    let mut app = harness();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_millis(200),
    ))
    .init_asset::<AudioSource>()
    .add_systems(
        Update,
        (step_ai_lan_and_events, step_fx_and_auto_pass).chain(),
    );
    for device in [DeviceFormFactor::DesktopWindow, DeviceFormFactor::Handheld] {
        {
            let mut a = st(&mut app);
            a.form_factor = device;
            a.reduced_motion = true;
            a.audio_settings.muted = true;
            a.ai_rng = GameRng::new(4);
            a.start_ai_match(MatchMode::QuickAi(Difficulty::Normal), Some(Faction::Ember));
            // Leave no playable cards in the local hand for the first turn.
            let g = a.match_state.as_mut().unwrap();
            g.player_mut(PlayerId::P0).hand.clear();
            g.player_mut(PlayerId::P0).deck = vec!["0001".into(); 30];
            assert!(a.auto_pass);
        }
        for _ in 0..120 {
            app.update();
            if st(&mut app).match_state.as_ref().unwrap().round >= 3 {
                break;
            }
        }
        let a = st(&mut app);
        let g = a.match_state.as_ref().unwrap();
        assert!(g.round >= 3, "{device:?} stopped in {:?}", g.phase);
        assert!(g
            .log
            .iter()
            .any(|e| e.actor == PlayerId::P1 && matches!(e.action, Action::PlayLand { .. })));
        assert!(g
            .log
            .iter()
            .any(|e| e.actor == PlayerId::P1 && matches!(e.action, Action::PlaySoldier { .. })));
    }
}
