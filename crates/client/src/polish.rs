//! v0.7.0 board-feel helpers: target-picker options, on-screen numpad, card-travel
//! splines, particle bursts, tutorial steps, and Arena-style auto-pass.
//!
//! Everything here is pure data/logic (no Bevy types) so it is unit-testable headlessly
//! and shared by touch, gamepad, and mouse/keyboard paths.

use fcg_core::card::CardDatabase;
use fcg_core::state::{Action, GameState, PlayerId, TargetChoice};

/// One selectable choice in the target-picker overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetOption {
    pub action: Action,
    pub label: String,
    /// Permanent the choice points at (for highlighting on the board), if any.
    pub permanent: Option<u64>,
    /// True when the choice targets a player.
    pub player: Option<PlayerId>,
}

fn target_of(action: &Action) -> Option<&TargetChoice> {
    match action {
        Action::PlaySoldier { target, .. }
        | Action::PlayRelic { target, .. }
        | Action::CastSpell { target, .. }
        | Action::ActivateAbility { target, .. } => Some(target),
        _ => None,
    }
}

fn hand_index_of(action: &Action) -> Option<usize> {
    match action {
        Action::PlayLand { hand_index }
        | Action::PlaySoldier { hand_index, .. }
        | Action::PlayRelic { hand_index, .. }
        | Action::CastSpell { hand_index, .. } => Some(*hand_index),
        _ => None,
    }
}

/// Describe a target choice in player-friendly words.
pub fn describe_target(
    _db: &CardDatabase,
    state: &GameState,
    actor: PlayerId,
    t: &TargetChoice,
) -> String {
    describe_target_in(&state.permanents, actor, t)
}

fn describe_target_in(
    permanents: &[fcg_core::state::Permanent],
    actor: PlayerId,
    t: &TargetChoice,
) -> String {
    let perm_name = |id: u64| -> String {
        permanents
            .iter()
            .find(|p| p.id == id)
            .map(|p| {
                let side = if p.controller == actor {
                    "your"
                } else {
                    "enemy"
                };
                if p.card_type == fcg_core::card::CardType::Soldier {
                    format!(
                        "{} ({} soldier {}/{}) [#{id}]",
                        p.name,
                        side,
                        p.base_attack + p.temp_attack,
                        p.base_health + p.temp_health - p.damage
                    )
                } else {
                    format!("{} ({} permanent) [#{id}]", p.name, side)
                }
            })
            .unwrap_or_else(|| format!("permanent #{id}"))
    };
    match t {
        TargetChoice::None => "No target".to_string(),
        TargetChoice::Permanent(id) => perm_name(*id),
        TargetChoice::Player(p) => {
            if *p == actor {
                "Yourself".to_string()
            } else {
                "Opponent".to_string()
            }
        }
        TargetChoice::TwoPermanents(a, b) => format!("{} + {}", perm_name(*a), perm_name(*b)),
        TargetChoice::ThreePermanents(a, b, c) => {
            format!("{} + {} + {}", perm_name(*a), perm_name(*b), perm_name(*c))
        }
        TargetChoice::DiscardIndex(i) => format!("Discard card #{}", i + 1),
    }
}

fn option_for(
    permanents: &[fcg_core::state::Permanent],
    actor: PlayerId,
    action: Action,
) -> TargetOption {
    let mut label = match target_of(&action) {
        Some(t) => describe_target_in(permanents, actor, t),
        None => match &action {
            Action::EquipGear { soldier_id, .. } => {
                format!(
                    "Equip onto {}",
                    describe_target_in(permanents, actor, &TargetChoice::Permanent(*soldier_id))
                )
            }
            Action::ActivateMend { .. } => "Mend (clear all damage)".to_string(),
            _ => "Play".to_string(),
        },
    };
    if let Action::CastSpell { chosen_x, mode, .. } = &action {
        if *chosen_x > 0 {
            label = format!("{} [X={}]", label, chosen_x);
        }
        if *mode > 0 {
            label = format!("{} [Mode {}]", label, mode + 1);
        }
    }
    let permanent = match target_of(&action) {
        Some(TargetChoice::Permanent(id)) => Some(*id),
        Some(TargetChoice::TwoPermanents(a, _) | TargetChoice::ThreePermanents(a, _, _)) => {
            Some(*a)
        }
        _ => match &action {
            Action::EquipGear { soldier_id, .. } => Some(*soldier_id),
            _ => None,
        },
    };
    let player = match target_of(&action) {
        Some(TargetChoice::Player(p)) => Some(*p),
        _ => None,
    };
    TargetOption {
        action,
        label,
        permanent,
        player,
    }
}

/// All legal ways to play the card at hand_index (engine-enumerated, so the picker
/// can never offer an illegal target).
pub fn hand_card_options(
    db: &CardDatabase,
    state: &GameState,
    actor: PlayerId,
    hand_index: usize,
) -> Vec<TargetOption> {
    if state.priority_player != actor {
        return Vec::new();
    }
    let hand = &state.player(actor).hand;
    let Some(card_id) = hand.get(hand_index) else {
        return Vec::new();
    };
    // Legal actions dedupe identical cards by first index; map to the first copy.
    let first_idx = hand.iter().position(|c| c == card_id).unwrap_or(hand_index);
    state
        .legal_actions(db)
        .into_iter()
        .filter(|a| hand_index_of(a) == Some(first_idx))
        .map(|a| {
            let mut a = a;
            match &mut a {
                Action::PlayLand { hand_index: hi }
                | Action::PlaySoldier { hand_index: hi, .. }
                | Action::PlayRelic { hand_index: hi, .. }
                | Action::CastSpell { hand_index: hi, .. } => *hi = hand_index,
                _ => {}
            }
            option_for(&state.permanents, actor, a)
        })
        .collect()
}

/// All legal activated abilities / equips / mend for a permanent you control.
pub fn permanent_options(
    db: &CardDatabase,
    state: &GameState,
    actor: PlayerId,
    permanent_id: u64,
) -> Vec<TargetOption> {
    if state.priority_player != actor {
        return Vec::new();
    }
    state
        .legal_actions(db)
        .into_iter()
        .filter(|a| match a {
            Action::ActivateAbility {
                permanent_id: p, ..
            }
            | Action::ActivateMend { permanent_id: p } => *p == permanent_id,
            Action::EquipGear { gear_id, .. } => *gear_id == permanent_id,
            _ => false,
        })
        .map(|a| option_for(&state.permanents, actor, a))
        .collect()
}

/// Battlefield entries for one controller, preserving each permanent's identity.
pub fn battlefield_entries(
    permanents: &[fcg_core::state::Permanent],
    controller: PlayerId,
) -> Vec<(u64, String)> {
    permanents
        .iter()
        .filter(|p| p.controller == controller)
        .map(|p| (p.id, p.card_id.clone()))
        .collect()
}

/// Guest hand-card choices, built only from the legal actions sent by the host.
pub fn guest_hand_card_options(view: &fcg_net::PlayerView, hand_index: usize) -> Vec<TargetOption> {
    let actor = view.viewer;
    if view.priority_player != actor || view.result.is_some() {
        return Vec::new();
    }
    let Some(card_id) = view.my_hand.get(hand_index) else {
        return Vec::new();
    };
    let first_idx = view
        .my_hand
        .iter()
        .position(|c| c == card_id)
        .unwrap_or(hand_index);
    view.legal_actions
        .iter()
        .cloned()
        .filter_map(|mut a| {
            let hi = match &mut a {
                Action::PlayLand { hand_index: hi }
                | Action::PlaySoldier { hand_index: hi, .. }
                | Action::PlayRelic { hand_index: hi, .. }
                | Action::CastSpell { hand_index: hi, .. } => hi,
                _ => return None,
            };
            if *hi != first_idx {
                return None;
            }
            *hi = hand_index;
            Some(option_for(&view.permanents, actor, a))
        })
        .collect()
}

/// Guest ability choices for one exact permanent, from the host's legal actions.
pub fn guest_permanent_options(view: &fcg_net::PlayerView, permanent_id: u64) -> Vec<TargetOption> {
    if view.priority_player != view.viewer || view.result.is_some() {
        return Vec::new();
    }
    view.legal_actions
        .iter()
        .filter(|a| match a {
            Action::ActivateAbility {
                permanent_id: p, ..
            }
            | Action::ActivateMend { permanent_id: p } => *p == permanent_id,
            Action::EquipGear { gear_id, .. } => *gear_id == permanent_id,
            _ => false,
        })
        .cloned()
        .map(|a| option_for(&view.permanents, view.viewer, a))
        .collect()
}

/// True when the options require the player to choose (more than one choice, or a real target).
pub fn action_target(action: &Action) -> Option<&TargetChoice> {
    target_of(action)
}

/// Whether an action remains legal in the latest host-provided guest view.
pub fn guest_action_is_legal(view: &fcg_net::PlayerView, action: &Action) -> bool {
    if view.priority_player != view.viewer || view.result.is_some() {
        return false;
    }
    if view.legal_actions.contains(action) {
        return true;
    }
    hand_index_of(action).is_some_and(|i| {
        guest_hand_card_options(view, i)
            .iter()
            .any(|o| &o.action == action)
    })
}

/// Every engine-legal move, including discards and individual combat choices.
pub fn all_move_options(
    db: &CardDatabase,
    permanents: &[fcg_core::state::Permanent],
    hand: &[String],
    actor: PlayerId,
    actions: Vec<Action>,
) -> Vec<TargetOption> {
    let card = |i: usize| {
        hand.get(i)
            .and_then(|id| db.get(id))
            .map(|c| c.name.clone())
            .unwrap_or_else(|| format!("Card {}", i + 1))
    };
    let perm = |id: u64| describe_target_in(permanents, actor, &TargetChoice::Permanent(id));
    actions
        .into_iter()
        .filter(|a| !matches!(a, Action::Concede))
        .map(|a| {
            let mut o = option_for(permanents, actor, a.clone());
            o.label = match &a {
                Action::PlayLand { hand_index } => format!("Play {}", card(*hand_index)),
                Action::PlaySoldier {
                    hand_index, target, ..
                }
                | Action::PlayRelic {
                    hand_index, target, ..
                }
                | Action::CastSpell {
                    hand_index, target, ..
                } => {
                    if *target == TargetChoice::None && o.label == "No target" {
                        format!("Play {}", card(*hand_index))
                    } else {
                        format!("Play {} -> {}", card(*hand_index), o.label)
                    }
                }
                Action::ActivateAbility { permanent_id, .. } => {
                    format!("{}: activate -> {}", perm(*permanent_id), o.label)
                }
                Action::ActivateMend { permanent_id } => format!("Mend {}", perm(*permanent_id)),
                Action::EquipGear { gear_id, .. } => {
                    format!("{}: {}", perm(*gear_id), o.label)
                }
                Action::DeclareAttackers { attackers } => {
                    if attackers.is_empty() {
                        "Attack with none".into()
                    } else {
                        format!(
                            "Attack with {}",
                            attackers
                                .iter()
                                .map(|id| perm(*id))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    }
                }
                Action::DeclareBlockers { assignments } => {
                    if assignments.is_empty() {
                        "No blocks".into()
                    } else {
                        assignments
                            .iter()
                            .map(|(b, a)| format!("{} blocks {}", perm(*b), perm(*a)))
                            .collect::<Vec<_>>()
                            .join("; ")
                    }
                }
                Action::PassPriority => "Pass priority".into(),
                Action::DiscardCard { hand_index } => format!("Discard {}", card(*hand_index)),
                other => format!("{:?}", other),
            };
            o
        })
        .collect()
}

pub fn needs_picker(options: &[TargetOption]) -> bool {
    if options.len() > 1 {
        return true;
    }
    options
        .first()
        .and_then(|o| target_of(&o.action))
        .is_some_and(|t| !matches!(t, TargetChoice::None))
}

/// Arena-style auto-pass: pass automatically only when passing is the sole legal action
/// (nothing to play, no attackers/blockers decision pending, no stack response available).
pub fn should_auto_pass(
    db: &CardDatabase,
    state: &GameState,
    actor: PlayerId,
    enabled: bool,
) -> bool {
    if !enabled || state.is_over() || state.priority_player != actor {
        return false;
    }
    if state.phase == fcg_core::state::Phase::BattleDeclareAttackers
        || state.phase == fcg_core::state::Phase::BattleDeclareBlockers
        || state.phase == fcg_core::state::Phase::CloseDiscard
    {
        // Combat and discard decisions are always left to the player.
        if state.phase != fcg_core::state::Phase::CloseDiscard {
            return false;
        }
    }
    let legal = state.legal_actions(db);
    !legal.is_empty() && legal.iter().all(|a| matches!(a, Action::PassPriority))
}

/// On-screen numpad keys for entering a LAN host IP on phones and TVs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumpadKey {
    Digit(char),
    Dot,
    Backspace,
    Clear,
    Connect,
}

impl NumpadKey {
    /// 4x4 layout, row-major, used for D-pad navigation.
    pub const GRID: [NumpadKey; 16] = [
        NumpadKey::Digit('1'),
        NumpadKey::Digit('2'),
        NumpadKey::Digit('3'),
        NumpadKey::Backspace,
        NumpadKey::Digit('4'),
        NumpadKey::Digit('5'),
        NumpadKey::Digit('6'),
        NumpadKey::Clear,
        NumpadKey::Digit('7'),
        NumpadKey::Digit('8'),
        NumpadKey::Digit('9'),
        NumpadKey::Dot,
        NumpadKey::Digit('0'),
        NumpadKey::Digit('0'),
        NumpadKey::Connect,
        NumpadKey::Connect,
    ];

    pub fn label(self) -> &'static str {
        match self {
            NumpadKey::Digit('1') => "1",
            NumpadKey::Digit('2') => "2",
            NumpadKey::Digit('3') => "3",
            NumpadKey::Digit('4') => "4",
            NumpadKey::Digit('5') => "5",
            NumpadKey::Digit('6') => "6",
            NumpadKey::Digit('7') => "7",
            NumpadKey::Digit('8') => "8",
            NumpadKey::Digit('9') => "9",
            NumpadKey::Digit(_) => "0",
            NumpadKey::Dot => ".",
            NumpadKey::Backspace => "<- Del",
            NumpadKey::Clear => "Clear",
            NumpadKey::Connect => "Connect",
        }
    }

    /// Apply an editing key to the IP text. Returns true if the text changed.
    pub fn apply(self, text: &mut String) -> bool {
        match self {
            NumpadKey::Digit(c) => {
                if text.len() < 15 {
                    text.push(c);
                    return true;
                }
                false
            }
            NumpadKey::Dot => {
                if text.len() < 15 && !text.ends_with('.') {
                    text.push('.');
                    return true;
                }
                false
            }
            NumpadKey::Backspace => text.pop().is_some(),
            NumpadKey::Clear => {
                let had = !text.is_empty();
                text.clear();
                had
            }
            NumpadKey::Connect => false,
        }
    }
}

/// Move a numpad focus index with D-pad deltas on the 4x4 grid.
pub fn numpad_move(index: usize, dx: isize, dy: isize) -> usize {
    let col = (index % 4) as isize;
    let row = (index / 4) as isize;
    let ncol = (col + dx).rem_euclid(4);
    let nrow = (row + dy).rem_euclid(4);
    (nrow * 4 + ncol) as usize
}

/// Quadratic Bezier point for card-travel splines.
pub fn bezier2(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), t: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let u = 1.0 - t;
    (
        u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
        u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1,
    )
}

/// Visual style of a travel/particle effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxStyle {
    Attack,
    Spell,
    Destroy,
    Summon,
    Draw,
}

impl FxStyle {
    pub fn color(self) -> [f32; 3] {
        match self {
            FxStyle::Attack => [1.0, 0.45, 0.25],
            FxStyle::Spell => [0.55, 0.65, 1.0],
            FxStyle::Destroy => [0.75, 0.75, 0.8],
            FxStyle::Summon => [0.55, 0.95, 0.6],
            FxStyle::Draw => [0.95, 0.88, 0.6],
        }
    }

    pub fn particle_count(self) -> usize {
        match self {
            FxStyle::Attack => 18,
            FxStyle::Spell => 22,
            FxStyle::Destroy => 26,
            FxStyle::Summon => 14,
            FxStyle::Draw => 6,
        }
    }
}

/// A card (or spell bolt) travelling along a spline.
#[derive(Debug, Clone)]
pub struct TravelFx {
    pub style: FxStyle,
    pub label: String,
    pub from: (f32, f32),
    pub ctrl: (f32, f32),
    pub to: (f32, f32),
    pub elapsed: f32,
    pub duration: f32,
}

impl TravelFx {
    pub fn new(style: FxStyle, label: String, from: (f32, f32), to: (f32, f32)) -> Self {
        let mid = ((from.0 + to.0) * 0.5, (from.1 + to.1) * 0.5);
        let ctrl = (mid.0 + (from.1 - to.1) * 0.25, mid.1 - 140.0);
        Self {
            style,
            label,
            from,
            ctrl,
            to,
            elapsed: 0.0,
            duration: 0.55,
        }
    }

    pub fn progress(&self) -> f32 {
        (self.elapsed / self.duration.max(0.01)).clamp(0.0, 1.0)
    }

    pub fn position(&self) -> (f32, f32) {
        // Ease-in-out for a snappy Arena-like feel.
        let t = self.progress();
        let eased = t * t * (3.0 - 2.0 * t);
        bezier2(self.from, self.ctrl, self.to, eased)
    }

    pub fn done(&self) -> bool {
        self.elapsed >= self.duration
    }
}

/// One particle in a burst.
#[derive(Debug, Clone)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub max_life: f32,
    pub size: f32,
    pub color: [f32; 3],
}

/// Deterministic particle burst (seeded LCG so replays look identical).
pub fn burst(style: FxStyle, at: (f32, f32), seed: u64) -> Vec<Particle> {
    let mut s = seed | 1;
    let mut next = || {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((s >> 33) as f32) / ((1u64 << 31) as f32)
    };
    let n = style.particle_count();
    (0..n)
        .map(|i| {
            let angle = (i as f32 / n as f32) * std::f32::consts::TAU + next() * 0.4;
            let speed = 90.0 + next() * 220.0;
            let life = 0.35 + next() * 0.45;
            Particle {
                x: at.0,
                y: at.1,
                vx: angle.cos() * speed,
                vy: angle.sin() * speed - 40.0,
                life,
                max_life: life,
                size: 4.0 + next() * 7.0,
                color: style.color(),
            }
        })
        .collect()
}

pub fn step_particles(particles: &mut Vec<Particle>, dt: f32) {
    for p in particles.iter_mut() {
        p.life -= dt;
        p.x += p.vx * dt;
        p.y += p.vy * dt;
        p.vy += 380.0 * dt;
        p.vx *= 1.0 - (1.8 * dt).min(0.9);
    }
    particles.retain(|p| p.life > 0.0);
}

/// Tutorial / hint steps: simple to read, with the deeper rule underneath.
#[derive(Debug, Clone, Copy)]
pub struct TutorialStep {
    pub title: &'static str,
    pub simple: &'static str,
    pub deep: &'static str,
}

pub const TUTORIAL_STEPS: [TutorialStep; 9] = [
    TutorialStep {
        title: "Welcome, Pilgrim!",
        simple: "Reduce your opponent from 20 life to 0.",
        deep: "You win by damage, by your opponent drawing from an empty deck, or by concession. A match can also end in a draw.",
    },
    TutorialStep {
        title: "Lands & Essence",
        simple: "Play one Land per turn. Lands make Essence, which pays for cards.",
        deep: "Essence empties between phases, so spend it while you can. Multi-color cards need colored Essence from matching lands.",
    },
    TutorialStep {
        title: "Soldiers",
        simple: "Soldiers fight for you. They usually can't attack the turn they arrive.",
        deep: "Rush lets a Soldier attack immediately. Keywords like Skyborne, Bulwark, and Nightveil change who can block whom.",
    },
    TutorialStep {
        title: "Spells & Targets",
        simple: "Tap a card in hand to play it. If it needs a target, a target picker opens.",
        deep: "Pick a target with touch, mouse, or the D-pad + A. Replies can be cast on the opponent's turn while the stack is open.",
    },
    TutorialStep {
        title: "Combat",
        simple: "Press Attack All or choose attackers, then the defender blocks.",
        deep: "Unblocked attackers hit the opponent. Blocked attackers and blockers deal damage to each other; damage clears at end of turn.",
    },
    TutorialStep {
        title: "Priority & Auto-Pass",
        simple: "Pass Priority (Space / A) moves the game forward.",
        deep: "Turn on Auto-Pass to skip moments where you have nothing to do. It never skips combat or discard decisions.",
    },
    TutorialStep {
        title: "Collection & Boosters",
        simple: "Every 30 minutes of active play earns a 14-card booster.",
        deep: "Each card has a per-device supply cap shown on the card. Trading moves cards between players but never refills supply.",
    },
    TutorialStep {
        title: "Campaign & XP",
        simple: "Win campaign battles to earn XP and level up.",
        deep: "Levels unlock chapters and rewards, never bonus stats in multiplayer, so every duel stays fair.",
    },
    TutorialStep {
        title: "LAN Multiplayer",
        simple: "Host or join a game on the same Wi-Fi. No server needed.",
        deep: "Both players must run the same version. Different versions appear greyed out with the reason. Use the on-screen numpad to type a host IP.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use fcg_core::card::Faction;
    use fcg_core::deck::build_starter_deck;

    fn db() -> CardDatabase {
        CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap()
    }

    #[test]
    fn bezier_hits_endpoints_and_curves() {
        let a = (0.0, 0.0);
        let c = (50.0, -100.0);
        let b = (100.0, 0.0);
        assert_eq!(bezier2(a, c, b, 0.0), a);
        assert_eq!(bezier2(a, c, b, 1.0), b);
        assert!(bezier2(a, c, b, 0.5).1 < 0.0);
    }

    #[test]
    fn travel_and_particles_finish_and_expire() {
        let mut fx = TravelFx::new(
            FxStyle::Attack,
            "Strike".into(),
            (10.0, 500.0),
            (300.0, 100.0),
        );
        fx.elapsed = 0.55;
        assert!(fx.done());
        let mut ps = burst(FxStyle::Destroy, (100.0, 100.0), 7);
        assert_eq!(ps.len(), FxStyle::Destroy.particle_count());
        for _ in 0..120 {
            step_particles(&mut ps, 1.0 / 60.0);
        }
        assert!(ps.is_empty());
    }

    #[test]
    fn numpad_edits_ip_and_navigates_grid() {
        let mut ip = String::new();
        for k in [
            NumpadKey::Digit('1'),
            NumpadKey::Digit('9'),
            NumpadKey::Dot,
            NumpadKey::Dot,
            NumpadKey::Digit('2'),
        ] {
            k.apply(&mut ip);
        }
        assert_eq!(ip, "19.2");
        NumpadKey::Backspace.apply(&mut ip);
        assert_eq!(ip, "19.");
        NumpadKey::Clear.apply(&mut ip);
        assert!(ip.is_empty());
        assert_eq!(numpad_move(0, 1, 0), 1);
        assert_eq!(numpad_move(0, -1, 0), 3);
        assert_eq!(numpad_move(0, 0, 1), 4);
        assert_eq!(NumpadKey::GRID.len(), 16);
    }

    #[test]
    fn target_options_come_from_engine_legal_actions() {
        let db = db();
        let d0 = build_starter_deck(&db, Faction::Ember);
        let d1 = build_starter_deck(&db, Faction::Verdant);
        let state = GameState::new(&db, d0, d1, 5).unwrap();
        let actor = state.priority_player;
        let legal = state.legal_actions(&db);
        for i in 0..state.player(actor).hand.len() {
            let opts = hand_card_options(&db, &state, actor, i);
            for o in &opts {
                assert!(
                    legal.contains(&o.action),
                    "picker offered an illegal action"
                );
                assert!(!o.label.is_empty());
            }
        }
        assert!(!should_auto_pass(&db, &state, actor, false));
        assert_eq!(TUTORIAL_STEPS.len(), 9);
    }
}
