//! Presentation runs downstream of the rules. Effects live independently of
//! rebuilt controls, and never perform actions, alter results or consume input.

use super::{board::Anchor, theater::Art, *};
use crate::anim::{event_to_animation, AnimationKind as Kind};
use bevy::ui::FocusPolicy;
use fcg_core::state::{Phase, PlayerHit, TimeOfDay};
use std::collections::VecDeque;
use std::{
    f32::consts::{PI, TAU},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Spot {
    Hand(PlayerId),
    Card(usize),
    Unit(u64),
    Life(PlayerId),
    Deck(PlayerId),
    Middle,
    Banner,
    PhaseBar,
}

#[derive(Debug)]
struct Cue {
    kind: Kind,
    from: Spot,
    to: Spot,
    face: Option<String>,
    damage: Option<u32>,
    text: String,
    tint: Color,
    duration: f32,
    delay: f32,
    // A single cue owns the sound, even when its animation has many parts.
    sound: Option<&'static str>,
}

const GOLD: Color = Color::srgb(1., 0.76, 0.32);
const BLUE: Color = Color::srgb(0.34, 0.83, 1.);
const FIRE: Color = Color::srgb(1., 0.37, 0.17);
const MINT: Color = Color::srgb(0.32, 1., 0.67);
const AMETHYST: Color = Color::srgb(0.76, 0.47, 1.);
const LUNGE_START: f32 = 0.44;
const MAX_PENDING: usize = 32;
const MAX_PARTS: usize = 240;

#[derive(Default)]
pub(super) struct Timeline {
    pending: Vec<Cue>,
    // Read one source at a time, even when damage resolves simultaneously.
    combat: VecDeque<Cue>,
    combat_delay: f32,
    // A disappearing permanent must still resolve to its previous position.
    previous: HashMap<Spot, Vec2>,
    lock: f32,
    opened: bool,
}

impl Timeline {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn busy(&self) -> bool {
        self.lock > 0.
    }

    #[cfg(test)]
    pub(super) fn last_face(&self) -> Option<&str> {
        self.pending.last()?.face.as_deref()
    }

    fn push(&mut self, mut cue: Cue) {
        if cue.kind == Kind::CombatLunge {
            if self.combat.len() < MAX_PENDING {
                self.combat.push_back(cue);
            }
            // Let automation pause for the reveal, with a ceiling on large armies.
            let duration = self.combat.iter().map(|c| c.duration).sum::<f32>();
            self.lock = self.lock.max((self.combat_delay + duration).min(3.2));
            return;
        }
        // Salvos overlap, but never indefinitely queue behind an earlier turn.
        let lane = self.pending.iter().filter(|c| c.kind == cue.kind).count();
        cue.delay += 0.055 * lane.min(6) as f32;
        if matches!(
            cue.kind,
            Kind::CastArc
                | Kind::DrawFlip
                | Kind::SummonBurst
                | Kind::ShatterFade
                | Kind::ImpactShake
                | Kind::LandDrop
                | Kind::TurnBanner
        ) {
            self.lock = self.lock.max(cue.delay + cue.duration * 0.57);
        }
        if self.pending.len() == MAX_PENDING {
            self.pending.remove(0);
        }
        self.pending.push(cue);
    }
}

fn hue(app: &GameAppState, id: &str) -> Color {
    match app.db.get(id).and_then(|c| c.factions.first()) {
        Some(Faction::Verdant) => MINT,
        Some(Faction::Frost) => BLUE,
        Some(Faction::Shadow) => AMETHYST,
        Some(Faction::Ember) => FIRE,
        _ => GOLD,
    }
}

fn cue(kind: Kind, from: Spot, to: Spot, tint: Color, duration: f32) -> Cue {
    Cue {
        kind,
        from,
        to,
        tint,
        duration,
        face: None,
        damage: None,
        text: String::new(),
        delay: 0.,
        sound: None,
    }
}

// The results screen replaces the board immediately on lethal damage.
fn skip_motion(app: &GameAppState) -> bool {
    app.reduced_motion
        || app.screen == AppScreen::VictorySummary
        || app.match_state.as_ref().is_some_and(GameState::is_over)
}

pub(super) fn enqueue(app: &mut GameAppState, ev: &GameEvent) {
    use GameEvent::*;
    use Spot::*;
    // Damage attribution is metadata. Rewards and the local player's result
    // are announced separately, including on a guest's final snapshot.
    if matches!(
        ev,
        DamageAttributed { .. }
            | TradeCompleted { .. }
            | LevelUp { .. }
            | BoosterOpened { .. }
            | MatchEnded { .. }
    ) {
        return;
    }
    let immediate = skip_motion(app);
    let spec = event_to_animation(ev);
    let mut sound = None;
    // A blocker can die in the same action as its declaration, so its sound
    // cannot depend on a surviving face. Attackers have individual cues below.
    if !matches!(ev, CombatDeclared { blockers, .. } if blockers.is_empty()) {
        let key = event_to_sfx(ev, crate::infer_event_faction(&app.db, ev));
        if immediate {
            app.pending_sfx.push(key.into());
            return;
        }
        if matches!(
            spec.kind,
            Kind::LandDrop
                | Kind::SummonBurst
                | Kind::ShatterFade
                | Kind::ImpactShake
                | Kind::EquipSnap
                | Kind::CounterFizzle
        ) {
            sound = Some(key);
        } else {
            app.pending_sfx.push(key.into());
        }
    }
    let me = app.local_actor();
    let mut c = cue(
        spec.kind,
        Middle,
        Middle,
        GOLD,
        (spec.duration_secs * 2.).max(0.42),
    );
    c.sound = sound;
    match ev {
        CardDrawn { player, card_id } => {
            c.from = Deck(*player);
            c.to = Hand(*player);
            c.tint = BLUE;
            // Redact at scheduling time, before any filename lookup or tint.
            if *player == me {
                c.face = Some(card_id.clone());
                let hand = app.match_state.as_ref().map(|s| &s.player(me).hand);
                if let Some(i) = hand.and_then(|h| h.iter().rposition(|id| id == card_id)) {
                    c.to = Card(i);
                }
                c.tint = hue(app, card_id);
            }
        }
        LandPlayed {
            player,
            card_id,
            permanent_id,
        }
        | PermanentEnteredPlay {
            player,
            card_id,
            permanent_id,
        } => {
            c.from = if matches!(ev, LandPlayed { .. }) {
                Hand(*player)
            } else {
                Middle
            };
            c.to = Unit(*permanent_id);
            c.face = Some(card_id.clone());
            c.tint = hue(app, card_id);
            c.duration = 0.63;
        }
        PermanentTapped {
            permanent_id,
            tapped,
        } => {
            c.to = Unit(*permanent_id);
            c.tint = if *tapped { GOLD } else { MINT };
        }
        PermanentDestroyed {
            permanent_id,
            card_id,
            ..
        } => {
            c.to = Unit(*permanent_id);
            c.from = c.to;
            c.face = (!card_id.is_empty()).then(|| card_id.clone());
            c.tint = FIRE;
            c.delay = 0.14;
        }
        DamageDealt {
            target_permanent,
            target_player,
            amount,
            is_combat,
        } => {
            c.to = target_permanent
                .map(Unit)
                .or_else(|| target_player.map(Life))
                .unwrap_or(Middle);
            c.tint = if *is_combat { FIRE } else { AMETHYST };
            c.text = format!("-{amount}");
            c.duration = 0.74;
        }
        LifeChanged { player, delta, .. } => {
            c.to = Life(*player);
            c.text = format!("{delta:+}");
            c.tint = if *delta < 0 { FIRE } else { MINT };
            c.duration = 0.9;
        }
        TriggerFired { source_id, .. } => {
            c.to = Unit(*source_id);
            c.tint = GOLD;
        }
        StackPushed {
            controller,
            card_id,
        } => {
            c.from = Hand(*controller);
            c.face = Some(card_id.clone());
            c.tint = hue(app, card_id);
            c.duration = 0.78;
        }
        StackResolved { card_id, .. } => {
            c.tint = hue(app, card_id);
        }
        SpellCountered { card_id, .. } => {
            c.face = Some(card_id.clone());
            c.tint = AMETHYST;
            c.text = "COUNTERED".into();
        }
        GearEquipped {
            gear_id,
            target_soldier,
        } => {
            c.from = Unit(*gear_id);
            c.to = Unit(*target_soldier);
        }
        CrystalStored { player, .. } | CrystalSpent { player, .. } => {
            c.to = Life(*player);
            c.text = spec.label;
            c.tint = BLUE;
        }
        SpellAmplified { .. } => {
            c.text = "AMPLIFIED".into();
            c.tint = BLUE;
        }
        TokenCreated { permanent_id, .. } => {
            c.to = Unit(*permanent_id);
            c.tint = MINT;
        }
        CardMoved {
            player,
            permanent_id,
            card_id,
            to,
            ..
        } => {
            c.from = permanent_id.map(Unit).unwrap_or(Middle);
            c.to = if *to == fcg_core::ux::Zone::Hand {
                Hand(*player)
            } else {
                Deck(*player)
            };
            if *player == me {
                c.face = Some(card_id.clone());
            }
        }
        CardDiscarded { player, card_id } => {
            c.from = Hand(*player);
            c.to = Deck(*player);
            c.tint = AMETHYST;
            if *player == me {
                c.face = Some(card_id.clone());
            }
        }
        DeckShuffled { player } => c.to = Deck(*player),
        TurnStarted {
            active_player,
            turn_number,
            ..
        } => {
            c.to = Banner;
            let side = if *active_player == me {
                "YOUR TURN"
            } else {
                "RIVAL TURN"
            };
            c.text = format!("{side}   /   {turn_number:02}");
            c.tint = if *active_player == me { GOLD } else { BLUE };
            c.duration = 1.1;
        }
        PhaseChanged { phase, .. } => {
            // First build is already announced by the turn banner.
            c.text = match phase {
                Phase::BattleDeclareAttackers => "ATTACK",
                Phase::BattleDeclareBlockers => "DEFEND",
                Phase::SecondBuild => "SECOND BUILD",
                Phase::CloseDiscard => "DISCARD",
                Phase::FirstBuild | Phase::GameOver => return,
            }
            .into();
            c.duration = 0.72;
            c.to = Spot::PhaseBar;
        }
        PriorityPassed { player } => {
            c.tint = BLUE;
            c.to = Life(player.opponent());
        }
        TimeOfDayChanged { time_of_day } => {
            c.tint = if *time_of_day == TimeOfDay::Night {
                AMETHYST
            } else {
                GOLD
            };
            c.duration = 1.18;
        }
        CombatDeclared {
            attackers,
            blockers,
        } => {
            // Blocker assignments are (defender id, attacker id).
            let units = if app.match_mode == MatchMode::LanGuest {
                app.lan.guest_view.as_ref().map(|v| v.permanents.as_slice())
            } else {
                app.match_state.as_ref().map(|s| s.permanents.as_slice())
            }
            .unwrap_or_default();
            let mut lunge = |id, target: Option<u64>| {
                let unit = units.iter().find(|p| p.id == id);
                let attack = target.is_none().then(|| {
                    // Public permanents also carry factions for summoned tokens.
                    let faction = unit.and_then(|p| p.factions.first().copied());
                    event_to_sfx(ev, faction)
                });
                let Some(p) = unit.filter(|_| !immediate) else {
                    if let Some(key) = attack {
                        app.pending_sfx.push(key.into());
                    }
                    return;
                };
                // A declaration threatens the centre line. Only a resolved hit
                // travels all the way to a player's life badge.
                let mut shot = cue(
                    Kind::CombatLunge,
                    Unit(id),
                    target.map(Unit).unwrap_or(Middle),
                    if target.is_some() { BLUE } else { GOLD },
                    1.04,
                );
                shot.sound = attack;
                shot.face = (!p.card_id.is_empty()).then(|| p.card_id.clone());
                let role = if target.is_some() {
                    "BLOCKING"
                } else {
                    "ATTACKING"
                };
                shot.text = format!("{role}  •  {}", p.name);
                app.cinema.push(shot);
            };
            if blockers.is_empty() {
                for id in attackers {
                    lunge(*id, None);
                }
            } else {
                for (blocker, attacker) in blockers {
                    lunge(*blocker, Some(*attacker));
                }
            }
            return;
        }
        // Attribution supplements a single impact. Other scenes animate their own rewards.
        DamageAttributed { .. }
        | TradeCompleted { .. }
        | LevelUp { .. }
        | BoosterOpened { .. }
        | MatchEnded { .. } => return,
    }
    app.cinema.push(c);
}

/// One public source per real hit. A persistent recap is available in Moves
/// and on the results screen, including when motion is reduced or a hit is lethal.
pub(super) fn player_hits(app: &mut GameAppState, hits: &[PlayerHit]) {
    if hits.is_empty() {
        return;
    }
    let me = app.local_actor();
    let mut report = Vec::new();
    // Retire queued previews once we know the result, preserving earlier hits.
    app.cinema.combat.retain(|c| matches!(c.to, Spot::Life(_)));
    for hit in hits {
        let recipient = if hit.defender == me { "you" } else { "rival" };
        let label = format!("{} hit {recipient} for {}", hit.name, hit.amount);
        report.push(label.clone());
        if skip_motion(app) {
            app.pending_sfx.push("damage_combat".into());
            continue;
        }
        let tint = if hit.defender == me { FIRE } else { MINT };
        let mut shot = cue(
            Kind::CombatLunge,
            Spot::Unit(hit.source),
            Spot::Life(hit.defender),
            tint,
            1.65,
        );
        shot.sound = Some("damage_combat");
        shot.damage = Some(hit.amount);
        shot.face = (!hit.card_id.is_empty()).then(|| hit.card_id.clone());
        shot.text = label;
        app.cinema.push(shot);
    }
    app.status_banner = if report.len() == 1 {
        report[0].clone()
    } else {
        format!("{} hits • Details in Moves", report.len())
    };
    app.combat_report = report.join("  /  ");
}

// A guest gets public snapshots only; synthesize effects from visible changes
// without requesting the peer's hand or private history.
pub(super) fn guest_update(app: &mut GameAppState, view: &fcg_net::PlayerView) {
    use GameEvent::*;
    let Some(old) = &app.lan.guest_view else {
        return;
    };
    if old.last_seq == view.last_seq {
        return;
    }
    let mut events = Vec::new();
    let me = view.viewer;
    for (player, before, after) in [
        (me, old.my_life, view.my_life),
        (me.opponent(), old.opp_life, view.opp_life),
    ] {
        if after != before {
            // A guest sees aggregate life changes. Use the authoritative
            // breakdown instead of guessing damage from printed attack.
            let damage: i64 = view
                .player_hits
                .iter()
                .filter(|hit| hit.defender == player)
                .map(|hit| i64::from(hit.amount))
                .sum();
            let delta = i64::from(after) - i64::from(before) + damage;
            if delta == 0 {
                continue;
            }
            events.push(LifeChanged {
                player,
                delta: delta.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                new_life: after,
            });
        }
    }
    if view.turn_number != old.turn_number {
        events.push(TurnStarted {
            turn_number: view.turn_number,
            round: view.round,
            active_player: view.active_player,
        });
    } else if view.phase != old.phase {
        events.push(PhaseChanged {
            phase: view.phase,
            active_player: view.active_player,
        });
    }
    if view.time_of_day != old.time_of_day {
        events.push(TimeOfDayChanged {
            time_of_day: view.time_of_day,
        });
    }
    if view.combat != old.combat && !view.combat.attackers.is_empty() {
        events.push(CombatDeclared {
            attackers: view.combat.attackers.clone(),
            blockers: view.combat.blockers.clone(),
        });
    }
    for card in view.my_hand.iter().skip(old.my_hand.len()) {
        events.push(CardDrawn {
            player: me,
            card_id: card.clone(),
        });
    }
    if view.opp_hand_count > old.opp_hand_count {
        events.push(CardDrawn {
            player: me.opponent(),
            card_id: String::new(),
        });
    }
    if view.stack.len() > old.stack.len() {
        for s in view.stack.iter().skip(old.stack.len()) {
            events.push(StackPushed {
                controller: s.controller,
                card_id: s.card_id.clone(),
            });
        }
    } else if view.stack.len() < old.stack.len() {
        if let Some(s) = old.stack.last() {
            events.push(StackResolved {
                controller: s.controller,
                card_id: s.card_id.clone(),
            });
        }
    }
    for p in &view.permanents {
        let id = p.id;
        if let Some(prev) = old.permanents.iter().find(|q| q.id == id) {
            if p.tapped != prev.tapped {
                events.push(PermanentTapped {
                    permanent_id: id,
                    tapped: p.tapped,
                });
            }
            if p.damage > prev.damage {
                events.push(DamageDealt {
                    target_permanent: Some(id),
                    target_player: None,
                    amount: p.damage.abs_diff(prev.damage),
                    is_combat: !old.combat.attackers.is_empty(),
                });
            }
        } else if p.is_token {
            events.push(TokenCreated {
                player: p.controller,
                token_name: p.name.clone(),
                permanent_id: id,
            });
        } else if p.card_type == CardType::Land {
            events.push(LandPlayed {
                player: p.controller,
                card_id: p.card_id.clone(),
                permanent_id: id,
            });
        } else {
            events.push(PermanentEnteredPlay {
                player: p.controller,
                card_id: p.card_id.clone(),
                permanent_id: id,
            });
        }
    }
    for p in &old.permanents {
        if !view.permanents.iter().any(|q| q.id == p.id) {
            events.push(PermanentDestroyed {
                owner: p.owner,
                card_id: p.card_id.clone(),
                permanent_id: p.id,
                was_soldier: p.card_type == CardType::Soldier,
            });
        }
    }
    for event in events {
        enqueue(app, &event);
    }
    player_hits(app, &view.player_hits);
}

pub(super) fn install(app: &mut App) {
    // Layout and transform propagation finish in PostUpdate. Sample in Last
    // so newly spawned units have positions even on their first frame.
    app.add_systems(Last, score)
        .add_systems(Update, animate.after(super::rebuild_ui_when_dirty));
}

#[derive(Component)]
struct Moving {
    shot: Arc<Shot>,
    age: f32,
    part: Part,
    sound: Option<&'static str>,
}

struct Shot {
    cue: Cue,
    start: Vec2,
    end: Vec2,
    image: Option<Handle<Image>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Aura,
    Arc(u8),
    Face,
    Halo,
    Source,
    Spark(u8),
    Text,
    Plaque,
    Sweep,
}

fn unit(viewport: Vec2) -> f32 {
    (viewport.x * 0.22).min(viewport.y * 0.15).clamp(42., 139.)
}

fn fallback(spot: Spot, me: PlayerId) -> Vec2 {
    use Spot::*;
    let side = |p| if p == me { 0.78 } else { 0.17 };
    match spot {
        Life(p) => Vec2::new(0.1, side(p)),
        Deck(p) => Vec2::new(0.91, side(p)),
        Hand(p) => Vec2::new(0.5, if p == me { 0.84 } else { 0.095 }),
        Card(_) => Vec2::new(0.5, 0.84),
        Unit(_) | Middle => Vec2::new(0.5, 0.465),
        Banner => Vec2::new(0.5, 0.39),
        PhaseBar => Vec2::new(0.5, 0.47),
    }
}

type AnchorQuery<'a> = (
    &'a GlobalTransform,
    &'a ComputedNode,
    Option<&'a UiAction>,
    Option<&'a Anchor>,
);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn score(
    mut commands: Commands,
    mut app: ResMut<GameAppState>,
    mut next: Local<HashMap<Spot, Vec2>>,
    anchors: Query<AnchorQuery, Or<(With<UiAction>, With<Anchor>)>>,
    active: Query<(), With<Moving>>,
    server: Res<AssetServer>,
    images: Res<Assets<Image>>,
    art: Res<Art>,
) {
    if app.screen != AppScreen::Match || app.reduced_motion {
        if app.cinema.opened || !app.cinema.pending.is_empty() {
            app.cinema.clear();
        }
        return;
    }

    let me = app.local_actor();
    if !app.cinema.opened {
        let first = if app.match_mode == MatchMode::LanGuest {
            app.lan.guest_view.as_ref().map(|s| s.active_player)
        } else {
            app.match_state.as_ref().map(|s| s.active_player)
        };
        let Some(first) = first else { return };
        app.cinema.opened = true;
        let mut intro = cue(Kind::TurnBanner, Spot::Middle, Spot::Banner, GOLD, 1.32);
        intro.text = if first == me {
            "YOU OPEN"
        } else {
            "RIVAL OPENS"
        }
        .into();
        app.cinema.push(intro);
    }

    let viewport = Vec2::from(app.viewport).max(Vec2::ONE);
    next.clear();
    let mut hands = Vec2::ZERO;
    let mut count = 0;
    for (global, node, action, anchor) in &anchors {
        if node.size().min_element() <= 0. {
            continue;
        }
        let pos = global.translation().truncate() * node.inverse_scale_factor() / viewport;
        if !pos.is_finite() {
            continue;
        }
        let point = pos.clamp(Vec2::splat(0.045), Vec2::splat(0.955));
        let spot = match (action, anchor) {
            (_, Some(Anchor::Deck(player))) => Spot::Deck(*player),
            (_, Some(Anchor::Life(player))) => Spot::Life(*player),
            (_, Some(Anchor::EnemyHand)) => Spot::Hand(me.opponent()),
            (Some(UiAction::PermanentClicked(id)), _) => Spot::Unit(*id),
            (Some(UiAction::PlayHandCard(i)), _) => {
                hands += point;
                count += 1;
                Spot::Card(*i)
            }
            _ => continue,
        };
        next.insert(spot, point);
    }
    if count > 0 {
        next.insert(Spot::Hand(me), hands / count as f32);
    }

    let mut budget = MAX_PARTS.saturating_sub(active.iter().len());
    let mut pending = std::mem::take(&mut app.cinema.pending);
    if app.cinema.combat_delay <= 0. && budget >= 28 {
        if let Some(attack) = app.cinema.combat.pop_front() {
            app.cinema.combat_delay = attack.duration;
            if let Some(amount) = attack.damage {
                let mut number = cue(Kind::LifePulse, attack.to, attack.to, FIRE, 0.74);
                number.delay = attack.duration * contact(attack.kind) - 0.06;
                number.text = format!("-{amount}");
                pending.insert(0, number);
            }
            pending.insert(0, attack);
        }
    }
    for mut cue in pending {
        let mut sound = cue.sound.take();
        if budget == 0 {
            if let Some(key) = sound {
                app.pending_sfx.push(key.into());
            }
            continue;
        }
        let locate = |spot| {
            next.get(&spot)
                .or_else(|| app.cinema.previous.get(&spot))
                .copied()
                .unwrap_or_else(|| fallback(spot, me))
        };
        let (start, end) = (locate(cue.from), locate(cue.to));
        let image = cue.face.as_deref().and_then(|id| {
            super::try_load_card_art(&mut app, &server, &images, id)
                .or_else(|| app.art_handles.get(id).cloned())
        });

        let shot = Arc::new(Shot {
            cue,
            start,
            end,
            image,
        });
        let c = &shot.cue;
        let mut emit = |part| {
            if budget == 0 {
                return;
            }
            budget -= 1;
            let z = match part {
                Part::Text => 48,
                Part::Plaque => 47,
                Part::Spark(_) => 46,
                Part::Face => 45,
                Part::Halo | Part::Source => 44,
                _ => 43,
            };
            let mut actor = commands.spawn((
                Moving {
                    shot: shot.clone(),
                    age: -c.delay,
                    part,
                    sound: sound.take(),
                },
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                FocusPolicy::Pass,
                ZIndex(z),
                Visibility::Hidden,
            ));
            match part {
                Part::Face => {
                    actor.insert(ImageNode::new(art.back.clone()));
                }
                Part::Aura | Part::Arc(_) | Part::Sweep => {
                    actor.insert(ImageNode::new(art.glow.clone()));
                }
                Part::Halo | Part::Source => {
                    actor.insert((BorderRadius::MAX, BorderColor(c.tint)));
                }
                Part::Text => {
                    actor.insert((
                        Text::new(c.text.clone()),
                        TextLayout::new_with_justify(JustifyText::Center),
                        TextFont {
                            font: art.body.clone(),
                            font_size: 22.,
                            ..default()
                        },
                        TextColor(c.tint),
                    ));
                }
                Part::Plaque => {
                    actor.insert((
                        BackgroundColor(Color::BLACK),
                        BorderColor(c.tint),
                        BorderRadius::all(Val::Px(6.)),
                    ));
                }
                Part::Spark(_) => {
                    actor.insert(BackgroundColor(c.tint));
                }
            }
        };
        use Kind::*;
        if !c.text.is_empty() {
            emit(Part::Text);
            emit(Part::Plaque);
        }
        if c.kind == LifePulse && c.delay > 0. && c.from == c.to {
            // The combat lunge already supplies the impact flash and sparks.
            continue;
        }
        if c.kind == DayNightShift {
            emit(Part::Sweep);
            continue;
        }
        if c.kind == CombatLunge {
            emit(Part::Source);
        }
        if has_face(c.kind) && (c.kind != CombatLunge || c.face.is_some()) {
            emit(Part::Face);
        }
        emit(Part::Aura);
        if matches!(c.kind, PriorityChime | TurnBanner | PhaseTick) {
            continue;
        }
        emit(Part::Halo);
        if has_trail(c.kind) {
            for i in 1..=6 {
                emit(Part::Arc(i));
            }
        }
        if !matches!(
            c.kind,
            TapRotate | UntapRotate | TriggerGlow | DeckRiffle | DrawFlip | SlideCard
        ) {
            for i in 0..12 {
                emit(Part::Spark(i));
            }
        }
    }
    std::mem::swap(&mut *next, &mut app.cinema.previous);
}

fn has_face(kind: Kind) -> bool {
    use Kind::*;
    matches!(
        kind,
        SlideCard
            | DrawFlip
            | LandDrop
            | CastArc
            | ShatterFade
            | CounterFizzle
            | SummonBurst
            | CombatLunge
            | DiscardSweep
            | DeckRiffle
    )
}

fn has_trail(kind: Kind) -> bool {
    use Kind::*;
    matches!(
        kind,
        DrawFlip | LandDrop | CastArc | CombatLunge | EquipSnap | SummonBurst | ImpactShake
    )
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn contact(kind: Kind) -> f32 {
    use Kind::*;
    match kind {
        CombatLunge => 0.68,
        ShatterFade | CounterFizzle => 0.31,
        ImpactShake => 0.22,
        EquipSnap | SummonBurst | LandDrop => 0.57,
        DrawFlip | SlideCard | DiscardSweep | CastArc => 0.64,
        _ => 0.,
    }
}

fn trajectory(kind: Kind, a: Vec2, b: Vec2, t: f32, w: f32) -> Vec2 {
    let t = t.clamp(0., 1.);
    let hit = contact(kind);
    match kind {
        Kind::CombatLunge => {
            // Lift the face, hold it long enough to identify it, then strike.
            let f = if t < LUNGE_START {
                0.18 * smooth(t / 0.25)
            } else if t < hit {
                0.18 + 0.82 * ((t - LUNGE_START) / (hit - LUNGE_START)).powi(2)
            } else {
                1. - smooth((t - hit) / (1. - hit))
            };
            a.lerp(b, f)
        }
        _ if has_trail(kind) || matches!(kind, Kind::SlideCard | Kind::DiscardSweep) => {
            let u = smooth(t / hit);
            let arch = 0.44 * w * (PI * u).sin();
            let normal = (b - a).normalize_or_zero().perp();
            a.lerp(b, u) + normal * arch
        }
        _ => b,
    }
}

type ActorQuery<'a> = (
    Entity,
    &'a mut Moving,
    &'a mut Node,
    &'a mut Transform,
    &'a mut Visibility,
    Option<&'a mut ImageNode>,
    Option<&'a mut BorderColor>,
    Option<&'a mut BackgroundColor>,
    Option<&'a mut TextColor>,
    Option<&'a mut TextFont>,
);

fn animate(
    mut commands: Commands,
    mut app: ResMut<GameAppState>,
    time: Res<Time>,
    art: Res<Art>,
    images: Res<Assets<Image>>,
    mut actors: Query<ActorQuery>,
) {
    let dt = time.delta_secs();
    app.cinema.combat_delay = (app.cinema.combat_delay - dt).max(0.);
    if app.cinema.lock > 0. {
        app.cinema.lock = (app.cinema.lock - dt).max(0.);
    }
    let view = Vec2::from(app.viewport).max(Vec2::ONE);
    let w = unit(view);
    for (e, mut moving, mut node, mut tf, mut visibility, image, border, bg, text, font) in
        &mut actors
    {
        moving.age += dt;
        if moving.sound.is_some() && app.screen == AppScreen::Match {
            let cue = &moving.shot.cue;
            let trigger = if cue.kind == Kind::CombatLunge && cue.damage.is_none() {
                LUNGE_START
            } else {
                contact(cue.kind)
            };
            if app.reduced_motion || moving.age >= cue.duration * trigger {
                if let Some(key) = moving.sound.take() {
                    app.pending_sfx.push(key.into());
                }
            }
        }
        let shot = &moving.shot;
        let c = &shot.cue;
        if app.screen != AppScreen::Match || app.reduced_motion || moving.age >= c.duration {
            commands.entity(e).despawn_recursive();
            continue;
        }
        if moving.age < 0. {
            continue;
        }
        let t = moving.age / c.duration;
        let kind = c.kind;
        if kind == Kind::PhaseTick && app.cinema.combat_delay > 0. {
            // The central phase strip stays visible behind the attack.
            *visibility = Visibility::Hidden;
            continue;
        }
        let locate =
            |spot, initial| app.cinema.previous.get(&spot).copied().unwrap_or(initial) * view;
        let a = locate(c.from, shot.start);
        let b = locate(c.to, shot.end);
        let point = |time| trajectory(kind, a, b, time, w);
        let hit = contact(kind);
        let impact = point(hit);
        let progress = ((t - hit) / (1. - hit)).clamp(0., 1.);
        let envelope = smooth(t / 0.1) * smooth((1. - t) / 0.26);
        let mut position = point(t);
        let mut angle = 0.;
        let size;
        let mut opacity = envelope;
        let mut color = c.tint;
        use Kind::*;
        match moving.part {
            Part::Face => {
                let flight = (t / hit.max(0.5)).min(1.);
                let mut scale = 0.68 + 0.4 * (PI * flight).sin();
                let mut flip = 1.;
                let mut front = true;
                angle = -0.16 * (1. - flight);
                match kind {
                    DrawFlip => {
                        let cosine = (PI * smooth((flight - 0.16) / 0.62)).cos();
                        flip = cosine.abs().max(0.02);
                        front = cosine < 0.;
                        scale *= 0.76;
                        angle = 0.3 * (1. - flight);
                    }
                    CombatLunge => {
                        scale = 0.62 + 0.77 * smooth(t / 0.2) * (1. - smooth((t - 0.45) / 0.25));
                        angle = (b.x - a.x).signum() * (t * TAU).sin() * 0.07;
                        let half = Vec2::new(w * 0.52, w * 0.72) * scale;
                        position =
                            position.clamp(half.min(view * 0.5), (view - half).max(view * 0.5));
                        position += Vec2::X * (progress * 38.).sin() * 5. * (1. - progress);
                    }
                    SummonBurst | LandDrop => {
                        scale += 0.22 * (1. - smooth(flight));
                        scale += 0.15 * (progress * TAU).sin() * (1. - progress);
                    }
                    ShatterFade | CounterFizzle => {
                        scale = 0.76 + 0.1 * (PI * t).sin();
                        angle = -0.42 * progress;
                        position.y += w * progress * progress;
                        position.x += (t * 42.).sin() * 4. * (1. - progress);
                        opacity *= 1. - smooth(progress * 1.6);
                    }
                    DeckRiffle => {
                        scale = 0.52;
                        angle = (t * TAU * 2.).sin() * 0.32;
                        position.x += w * angle;
                    }
                    CastArc => {
                        scale = 0.55 + 0.64 * smooth(flight);
                    }
                    DiscardSweep => {
                        scale *= 1. - flight * 0.4;
                        angle = flight * 0.9;
                    }
                    _ => {}
                }
                size = Vec2::new(w * flip, 1.4 * w) * scale;
                if let Some(mut image) = image {
                    let face = shot.image.as_ref().filter(|h| front && images.contains(*h));
                    image.image = face.unwrap_or(&art.back).clone();
                    image.color = Color::WHITE.with_alpha(opacity);
                }
            }
            Part::Aura => {
                let boost = (1. - progress).powi(4);
                size = Vec2::splat(w * (1.42 + 0.85 * boost));
                opacity *= if kind == PriorityChime { 0.35 } else { 0.75 };
                if matches!(kind, TurnBanner | PhaseTick) {
                    opacity *= 0.7;
                }
                if let Some(mut image) = image {
                    image.color = color.with_alpha(opacity);
                }
            }
            Part::Sweep => {
                size = view * Vec2::new(2.1, 1.4);
                position = Vec2::new(view.x * t, view.y * 0.3);
                if let Some(mut image) = image {
                    image.color = color.with_alpha(0.31 * envelope);
                }
            }
            Part::Arc(i) => {
                let lag = f32::from(i) * 0.024;
                let tail = point(t - lag);
                position = tail;
                let move_dir = point(t - lag + 0.02) - tail;
                angle = move_dir.to_angle();
                let energy = 1. - f32::from(i) / 8.;
                size = Vec2::new(w * 0.72, w * 0.36) * energy;
                opacity *= energy * (move_dir.length() / 5.).min(1.);
                if let Some(mut image) = image {
                    image.color = color.with_alpha(opacity);
                }
            }
            Part::Source => {
                position = a;
                size = Vec2::splat(w * (1.06 + 0.13 * (t * TAU * 2.).sin()));
                opacity *= 1. - smooth((t - 0.46) / 0.21);
                node.border = UiRect::all(Val::Px(3.));
                if let Some(mut border) = border {
                    border.0 = color.with_alpha(opacity);
                }
            }
            Part::Halo => {
                position = impact;
                let p = 1. - (1. - progress).powi(3);
                size = Vec2::splat(w * (0.28 + 1.33 * p));
                opacity *= smooth(progress * 16.) * (1. - progress).powi(2);
                node.border = UiRect::all(Val::Px(1. + (1. - p) * 4.));
                if let Some(mut border) = border {
                    border.0 = color.with_alpha(opacity);
                }
            }
            Part::Spark(i) => {
                let seed = f32::from(i);
                let dir = seed * 2.399_963 + 0.36;
                let speed = 0.46 + 0.61 * (seed * 4.75).cos().abs();
                let radius = speed * w * (1. - (1. - progress).powi(3));
                position = impact + Vec2::from_angle(dir) * radius;
                position.y += progress.powi(2) * 0.26 * w;
                angle = dir + progress * 0.35;
                size = Vec2::new(w * 0.22 * (1. - progress) + 2., 2.8 * speed);
                opacity *= smooth(progress * 16.) * (1. - progress);
                if i % 3 == 0 {
                    color = Color::WHITE;
                }
            }
            Part::Text | Part::Plaque => {
                let banner = matches!(kind, TurnBanner | PhaseTick);
                let is_hit = matches!(kind, ImpactShake | LifePulse);
                let combat = kind == CombatLunge;
                let safe = app.ui_bounds();
                let px = if combat {
                    (safe.width() / (c.text.chars().count() as f32 * 0.56 + 2.))
                        .clamp(11., (w * 0.25).clamp(17., 25.))
                } else if banner {
                    (w * 0.21).clamp(15., 25.)
                } else if is_hit {
                    (w * 0.28).clamp(20., 30.)
                } else {
                    15.
                };
                let width = ((c.text.chars().count() as f32 * 0.65 + 1.35) * px).min(view.x * 0.94);
                let pad = Vec2::new(width * 0.5 + 6., px);
                let mut pos = b;
                if combat {
                    // Anchor the label independently of the moving card.
                    pos.x = safe.center().x;
                    pos.y = safe.min.y + (safe.height() * 0.11).clamp(23., 89.);
                    if moving.part == Part::Text {
                        color = Color::srgb(1., 0.95, 0.80);
                    }
                } else if banner {
                    pos.y -= (1. - smooth(t * 4.)) * 18.;
                } else {
                    pos.y -= (0.12 + 0.52 * smooth(t)) * w;
                    if is_hit {
                        opacity *= smooth(progress * 12.);
                    }
                }
                position = pos.clamp(pad.min(view / 2.), (view - pad).max(view / 2.));
                let pop = (1. - smooth(progress * 3.)) * (PI * progress * 3.).sin();
                tf.scale = Vec3::splat(if combat { 1. } else { 1. + 0.13 * pop });
                if moving.part == Part::Text {
                    size = Vec2::new(width, px * 1.22);
                    if let Some(mut font) = font {
                        font.font_size = px;
                    }
                    if let Some(mut text) = text {
                        text.0 = color.with_alpha(opacity);
                    }
                } else {
                    size = Vec2::new(width, px * 1.7);
                    node.border = UiRect::all(Val::Px(1.));
                    if let Some(mut border) = border {
                        border.0 = color.with_alpha(0.83 * opacity);
                    }
                    color = Color::srgb(0.047, 0.061, 0.108);
                    opacity *= 0.96;
                }
            }
        }
        *visibility = if opacity < 0.01 {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        // Node automatically adds a transparent BackgroundColor, even to
        // glows and text. Preserve it on every part except solid geometry.
        if matches!(moving.part, Part::Spark(_) | Part::Plaque) {
            if let Some(mut bg) = bg {
                bg.0 = color.with_alpha(opacity.clamp(0., 1.));
            }
        }
        tf.rotation = Quat::from_rotation_z(angle);
        node.left = Val::Px(position.x - size.x * 0.5);
        node.top = Val::Px(position.y - size.y * 0.5);
        node.width = Val::Px(size.x);
        node.height = Val::Px(size.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flight_contact_tracks_portrait_landscape_and_device_rotation() {
        use Kind::*;
        let start = Vec2::new(0.83, 0.91);
        let end = Vec2::new(0.22, 0.27);
        for viewport in [
            Vec2::new(360., 740.),
            Vec2::new(740., 360.),
            Vec2::new(1280., 800.),
        ] {
            let (a, b) = (start * viewport, end * viewport);
            for kind in [
                CombatLunge,
                DrawFlip,
                SummonBurst,
                LandDrop,
                CastArc,
                ImpactShake,
                EquipSnap,
                DiscardSweep,
            ] {
                let sample = |time| trajectory(kind, a, b, time, unit(viewport));
                assert!(sample(0.).distance(a) < 0.01);
                assert!(sample(contact(kind)).distance(b) < 0.01);
                assert!(sample(1.).distance(if kind == CombatLunge { a } else { b }) < 0.01);
                assert!(sample(0.35).is_finite());
            }
        }
    }

    #[test]
    fn combat_displays_each_source_once_on_guest_and_preserves_a_static_recap() {
        use fcg_net::PlayerView;
        let mut app = GameAppState::new(DeviceFormFactor::Handheld, 360, 800);
        app.start_ai_match(MatchMode::QuickAi(Difficulty::Easy), None);
        app.match_mode = MatchMode::LanGuest;
        app.pending_sfx.clear();
        app.reduced_motion = false;
        let old = PlayerView::from_state(app.match_state.as_ref().unwrap(), PlayerId::P1);
        let mut next = old.clone();
        app.lan.guest_view = Some(old);
        next.last_seq += 1;
        next.my_life -= 5;
        let vampire = app.db.get_by_name("Vampire").unwrap();
        next.player_hits = vec![
            PlayerHit {
                source: 4,
                card_id: vampire.id.clone(),
                name: vampire.name.clone(),
                defender: PlayerId::P1,
                amount: 3,
            },
            PlayerHit {
                source: 9,
                card_id: String::new(),
                name: "Wolf".into(),
                defender: PlayerId::P1,
                amount: 2,
            },
        ];
        let wire = serde_json::to_vec(&next).unwrap();
        let decoded = serde_json::from_slice(&wire).unwrap();
        guest_update(&mut app, &decoded);
        assert_eq!(app.cinema.combat.len(), 2);
        let first = &app.cinema.combat[0];
        assert_eq!(first.from, Spot::Unit(4));
        assert_eq!(first.to, Spot::Life(PlayerId::P1));
        assert_eq!(first.face.as_ref(), Some(&next.player_hits[0].card_id));
        assert_eq!(first.text, "Vampire hit you for 3");
        assert_eq!(first.sound, Some("damage_combat"));
        assert!(app.pending_sfx.is_empty());
        assert!(app.cinema.combat[1].face.is_none());
        assert!(!app.cinema.pending.iter().any(|c| c.kind == Kind::LifePulse));
        app.lan.guest_view = Some(next.clone());
        guest_update(&mut app, &next);
        assert_eq!(app.cinema.combat.len(), 2);
        assert!(app.pending_sfx.is_empty());
        app.cinema.clear();
        app.reduced_motion = true;
        app.combat_report.clear();
        player_hits(&mut app, &next.player_hits);
        assert!(app.combat_report.contains("Vampire hit you for 3"));
        assert!(app.combat_report.contains("Wolf hit you for 2"));
        assert!(!app.cinema.busy());
        assert!(app.cinema.combat.is_empty());
        assert_eq!(app.pending_sfx, ["damage_combat", "damage_combat"]);
    }

    #[test]
    fn a_lunge_plays_one_impact_at_contact_even_when_a_frame_skips_over_it() {
        let mut state = GameAppState::new(DeviceFormFactor::Handheld, 360, 800);
        state.start_ai_match(MatchMode::QuickAi(Difficulty::Easy), None);
        state.pending_sfx.clear();
        player_hits(
            &mut state,
            &[PlayerHit {
                source: 7,
                card_id: String::new(),
                name: "Wolf".into(),
                defender: PlayerId::P0,
                amount: 2,
            }],
        );
        let mut game = App::new();
        game.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(100),
            ))
            .init_asset::<Image>()
            .init_resource::<Art>()
            .insert_resource(state);
        install(&mut game);
        game.update(); // Spawn the shot in Last.
        for _ in 0..11 {
            game.update();
        }
        // The contact occurs 1.122 seconds into the 1.65-second lunge.
        assert!(game
            .world()
            .resource::<GameAppState>()
            .pending_sfx
            .is_empty());
        game.update();
        assert_eq!(
            game.world().resource::<GameAppState>().pending_sfx,
            ["damage_combat"]
        );
        for _ in 0..7 {
            game.update();
        }
        assert_eq!(
            game.world().resource::<GameAppState>().pending_sfx,
            ["damage_combat"]
        );
    }

    #[test]
    fn no_secret_faces_or_colors_in_private_zones() {
        let mut state = GameAppState::new(DeviceFormFactor::DesktopWindow, 1280, 800);
        state.reduced_motion = false;
        for mode in [MatchMode::QuickAi(Difficulty::Easy), MatchMode::LanGuest] {
            state.match_mode = mode;
            let me = state.local_actor();
            for id in ["0001", "0002", "0003"] {
                enqueue(
                    &mut state,
                    &GameEvent::CardDrawn {
                        player: me.opponent(),
                        card_id: id.into(),
                    },
                );
                let draw = state.cinema.pending.last().unwrap();
                assert_eq!(draw.face, None);
                assert!(draw.text.is_empty());
                assert_eq!(draw.tint, BLUE);
                assert_eq!(draw.to, Spot::Hand(me.opponent()));
                enqueue(
                    &mut state,
                    &GameEvent::CardDrawn {
                        player: me,
                        card_id: id.into(),
                    },
                );
                assert_eq!(state.cinema.last_face(), Some(id));
            }
        }
    }

    #[test]
    fn bounded_salvos_and_reduced_motion_do_not_hold_priority() {
        let mut state = GameAppState::new(DeviceFormFactor::DesktopWindow, 1280, 800);
        let hit = GameEvent::DamageDealt {
            target_permanent: Some(2),
            target_player: None,
            amount: 6,
            is_combat: true,
        };
        state.reduced_motion = false;
        for _ in 0..100 {
            enqueue(&mut state, &hit);
        }
        assert_eq!(state.cinema.pending.len(), MAX_PENDING);
        assert!(state.cinema.busy());
        assert!(state.cinema.lock < 1.);
        state.cinema.clear();
        state.reduced_motion = true;
        enqueue(&mut state, &hit);
        assert!(!state.cinema.busy());
        assert!(state.cinema.pending.is_empty());
    }

    #[test]
    fn a_rebuilt_board_keeps_the_same_noninteractive_effect_entities() {
        let mut state = GameAppState::new(DeviceFormFactor::DesktopWindow, 1280, 800);
        state.reduced_motion = false;
        state.start_ai_match(MatchMode::QuickAi(Difficulty::Easy), None);
        enqueue(
            &mut state,
            &GameEvent::LifeChanged {
                player: PlayerId::P0,
                delta: 3,
                new_life: 23,
            },
        );
        let mut game = App::new();
        game.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<Art>()
            .insert_resource(state)
            .add_systems(Update, super::super::rebuild_ui_when_dirty);
        install(&mut game);
        game.update();
        let mut actors = game
            .world_mut()
            .query_filtered::<(Entity, &FocusPolicy), With<Moving>>();
        let ids: Vec<_> = actors
            .iter(game.world())
            .map(|(id, focus)| {
                assert!(matches!(focus, FocusPolicy::Pass));
                id
            })
            .collect();
        assert!(!ids.is_empty());
        {
            let mut state = game.world_mut().resource_mut::<GameAppState>();
            state.viewport = (430., 900.);
            state.dirty = true;
        }
        game.update();
        for &id in &ids {
            let part = game.world().get::<Moving>(id).unwrap().part;
            if !matches!(part, Part::Spark(_) | Part::Plaque) {
                assert_eq!(
                    game.world().get::<BackgroundColor>(id).unwrap().0.alpha(),
                    0.
                );
            }
        }
        game.world_mut().resource_mut::<GameAppState>().screen = AppScreen::MainMenu;
        game.update();
        assert_eq!(actors.iter(game.world()).count(), 0);
    }
}
