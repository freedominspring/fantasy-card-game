//! Exhaustive `GameEvent` -> Animation mapping and active animation timeline queue.

use fcg_core::ux::GameEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationKind {
    SlideCard,
    DrawFlip,
    LandDrop,
    TapRotate,
    UntapRotate,
    SummonBurst,
    ShatterFade,
    ImpactShake,
    LifePulse,
    TriggerGlow,
    CastArc,
    ResolveFlash,
    CounterFizzle,
    EquipSnap,
    CrystalOrbit,
    CrystalBeam,
    AmplifyNova,
    TokenPop,
    DiscardSweep,
    DeckRiffle,
    TurnBanner,
    PhaseTick,
    PriorityChime,
    DayNightShift,
    CombatLunge,
    BoosterSealBurst,
    LevelUpCrown,
    TradeExchangeArc,
    MatchFinale,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnimationSpec {
    pub kind: AnimationKind,
    pub duration_secs: f32,
    pub label: String,
    pub color_rgba: [f32; 4],
    pub shake_px: f32,
}

/// Exhaustively map EVERY `GameEvent` variant to a non-empty visual animation spec.
pub fn event_to_animation(event: &GameEvent) -> AnimationSpec {
    match event {
        GameEvent::CardMoved { .. } => AnimationSpec {
            kind: AnimationKind::SlideCard,
            duration_secs: 0.22,
            label: "Card Moved".into(),
            color_rgba: [0.9, 0.85, 0.7, 1.0],
            shake_px: 0.0,
        },
        GameEvent::CardDrawn { .. } => AnimationSpec {
            kind: AnimationKind::DrawFlip,
            duration_secs: 0.25,
            label: "Draw Card".into(),
            color_rgba: [0.75, 0.9, 1.0, 1.0],
            shake_px: 0.0,
        },
        GameEvent::LandPlayed { .. } => AnimationSpec {
            kind: AnimationKind::LandDrop,
            duration_secs: 0.24,
            label: "Land Played".into(),
            color_rgba: [0.55, 0.82, 0.55, 1.0],
            shake_px: 2.0,
        },
        GameEvent::PermanentTapped { tapped: true, .. } => AnimationSpec {
            kind: AnimationKind::TapRotate,
            duration_secs: 0.15,
            label: "Tap".into(),
            color_rgba: [0.85, 0.8, 0.6, 1.0],
            shake_px: 0.0,
        },
        GameEvent::PermanentTapped { tapped: false, .. } => AnimationSpec {
            kind: AnimationKind::UntapRotate,
            duration_secs: 0.15,
            label: "Ready".into(),
            color_rgba: [0.8, 0.95, 0.8, 1.0],
            shake_px: 0.0,
        },
        GameEvent::PermanentEnteredPlay { .. } => AnimationSpec {
            kind: AnimationKind::SummonBurst,
            duration_secs: 0.28,
            label: "Entered Play".into(),
            color_rgba: [1.0, 0.92, 0.65, 1.0],
            shake_px: 3.0,
        },
        GameEvent::PermanentDestroyed { .. } => AnimationSpec {
            kind: AnimationKind::ShatterFade,
            duration_secs: 0.35,
            label: "Destroyed".into(),
            color_rgba: [0.95, 0.3, 0.25, 1.0],
            shake_px: 6.0,
        },
        GameEvent::DamageDealt { amount, .. } | GameEvent::DamageAttributed { amount, .. } => {
            AnimationSpec {
                kind: AnimationKind::ImpactShake,
                duration_secs: 0.26,
                label: format!("-{} DMG", amount),
                color_rgba: [1.0, 0.28, 0.2, 1.0],
                shake_px: (*amount as f32 * 2.5).clamp(4.0, 14.0),
            }
        }
        GameEvent::LifeChanged { delta, .. } => AnimationSpec {
            kind: AnimationKind::LifePulse,
            duration_secs: 0.30,
            label: if *delta >= 0 {
                format!("+{} Life", delta)
            } else {
                format!("{} Life", delta)
            },
            color_rgba: if *delta >= 0 {
                [0.35, 0.95, 0.55, 1.0]
            } else {
                [0.95, 0.25, 0.25, 1.0]
            },
            shake_px: if *delta < 0 { 4.0 } else { 0.0 },
        },
        GameEvent::TriggerFired { description, .. } => AnimationSpec {
            kind: AnimationKind::TriggerGlow,
            duration_secs: 0.28,
            label: description.clone(),
            color_rgba: [1.0, 0.85, 0.35, 1.0],
            shake_px: 0.0,
        },
        GameEvent::StackPushed { .. } => AnimationSpec {
            kind: AnimationKind::CastArc,
            duration_secs: 0.26,
            label: "Spell Cast".into(),
            color_rgba: [0.7, 0.85, 1.0, 1.0],
            shake_px: 0.0,
        },
        GameEvent::StackResolved { .. } => AnimationSpec {
            kind: AnimationKind::ResolveFlash,
            duration_secs: 0.24,
            label: "Resolved".into(),
            color_rgba: [0.95, 0.95, 0.85, 1.0],
            shake_px: 0.0,
        },
        GameEvent::SpellCountered { .. } => AnimationSpec {
            kind: AnimationKind::CounterFizzle,
            duration_secs: 0.32,
            label: "Countered!".into(),
            color_rgba: [0.5, 0.7, 1.0, 1.0],
            shake_px: 4.0,
        },
        GameEvent::GearEquipped { .. } => AnimationSpec {
            kind: AnimationKind::EquipSnap,
            duration_secs: 0.22,
            label: "Equipped".into(),
            color_rgba: [0.9, 0.78, 0.45, 1.0],
            shake_px: 2.0,
        },
        GameEvent::CrystalStored { amount, .. } => AnimationSpec {
            kind: AnimationKind::CrystalOrbit,
            duration_secs: 0.30,
            label: format!("+{} Crystal", amount),
            color_rgba: [0.45, 0.88, 1.0, 1.0],
            shake_px: 0.0,
        },
        GameEvent::CrystalSpent { amount, .. } => AnimationSpec {
            kind: AnimationKind::CrystalBeam,
            duration_secs: 0.24,
            label: format!("-{} Crystal", amount),
            color_rgba: [0.55, 0.75, 1.0, 1.0],
            shake_px: 0.0,
        },
        GameEvent::SpellAmplified { .. } => AnimationSpec {
            kind: AnimationKind::AmplifyNova,
            duration_secs: 0.38,
            label: "AMPLIFIED!".into(),
            color_rgba: [0.6, 0.95, 1.0, 1.0],
            shake_px: 5.0,
        },
        GameEvent::TokenCreated { token_name, .. } => AnimationSpec {
            kind: AnimationKind::TokenPop,
            duration_secs: 0.25,
            label: format!("+1 {}", token_name),
            color_rgba: [0.6, 1.0, 0.75, 1.0],
            shake_px: 0.0,
        },
        GameEvent::CardDiscarded { .. } => AnimationSpec {
            kind: AnimationKind::DiscardSweep,
            duration_secs: 0.22,
            label: "Discarded".into(),
            color_rgba: [0.65, 0.55, 0.7, 1.0],
            shake_px: 0.0,
        },
        GameEvent::DeckShuffled { .. } => AnimationSpec {
            kind: AnimationKind::DeckRiffle,
            duration_secs: 0.30,
            label: "Shuffled".into(),
            color_rgba: [0.8, 0.8, 0.85, 1.0],
            shake_px: 1.0,
        },
        GameEvent::TurnStarted { turn_number, .. } => AnimationSpec {
            kind: AnimationKind::TurnBanner,
            duration_secs: 0.40,
            label: format!("Turn {}", turn_number),
            color_rgba: [1.0, 0.9, 0.55, 1.0],
            shake_px: 0.0,
        },
        GameEvent::PhaseChanged { phase, .. } => AnimationSpec {
            kind: AnimationKind::PhaseTick,
            duration_secs: 0.16,
            label: format!("{:?}", phase),
            color_rgba: [0.85, 0.85, 0.9, 1.0],
            shake_px: 0.0,
        },
        GameEvent::PriorityPassed { .. } => AnimationSpec {
            kind: AnimationKind::PriorityChime,
            duration_secs: 0.12,
            label: "Pass".into(),
            color_rgba: [0.75, 0.75, 0.8, 1.0],
            shake_px: 0.0,
        },
        GameEvent::TimeOfDayChanged { time_of_day } => AnimationSpec {
            kind: AnimationKind::DayNightShift,
            duration_secs: 0.50,
            label: format!("{:?}", time_of_day),
            color_rgba: [0.45, 0.5, 0.85, 1.0],
            shake_px: 0.0,
        },
        GameEvent::CombatDeclared { .. } => AnimationSpec {
            kind: AnimationKind::CombatLunge,
            duration_secs: 0.28,
            label: "Combat!".into(),
            color_rgba: [1.0, 0.55, 0.25, 1.0],
            shake_px: 4.0,
        },
        GameEvent::BoosterOpened { .. } => AnimationSpec {
            kind: AnimationKind::BoosterSealBurst,
            duration_secs: 0.65,
            label: "Booster Opened!".into(),
            color_rgba: [1.0, 0.85, 0.3, 1.0],
            shake_px: 3.0,
        },
        GameEvent::LevelUp { new_level } => AnimationSpec {
            kind: AnimationKind::LevelUpCrown,
            duration_secs: 0.70,
            label: format!("Level {}!", new_level),
            color_rgba: [1.0, 0.9, 0.35, 1.0],
            shake_px: 2.0,
        },
        GameEvent::TradeCompleted { .. } => AnimationSpec {
            kind: AnimationKind::TradeExchangeArc,
            duration_secs: 0.45,
            label: "Trade Complete!".into(),
            color_rgba: [0.45, 0.95, 0.75, 1.0],
            shake_px: 0.0,
        },
        GameEvent::MatchEnded { .. } => AnimationSpec {
            kind: AnimationKind::MatchFinale,
            duration_secs: 0.90,
            label: "Match Complete".into(),
            color_rgba: [1.0, 0.88, 0.4, 1.0],
            shake_px: 4.0,
        },
    }
}

/// Active animation entry ticked by the Bevy client every frame.
#[derive(Debug, Clone)]
pub struct ActiveAnimation {
    pub spec: AnimationSpec,
    pub elapsed_secs: f32,
}

impl ActiveAnimation {
    pub fn progress(&self) -> f32 {
        (self.elapsed_secs / self.spec.duration_secs.max(0.01)).clamp(0.0, 1.0)
    }

    pub fn is_done(&self) -> bool {
        self.elapsed_secs >= self.spec.duration_secs
    }
}
