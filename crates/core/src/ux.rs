//! MTG Arena-inspired gameplay UX API (mechanics & UX only, zero copied trade dress).
//!
//! Provides:
//! - Structured animation `GameEvent` stream (`CardMoved`, `PermanentTapped`, `DamageDealt`, etc.)
//! - Smart auto-pass priority with configurable `PhaseStops` and a `full_control` toggle
//! - Turn timer / rope state machine (`TurnTimerConfig`, `TurnTimerState`)
//! - Client highlight queries (`playable_hand_indices`, `valid_targets_for_hand_card`,
//!   `legal_attackers`, `legal_blockers_for_attacker`, and `preview_auto_tap_for_hand_card`)
//! - Mana-tap undo record (`ManaTapUndo`) for unwinding manual taps before commitment.

use crate::card::{CardDatabase, CardType, EssenceType};
use crate::state::*;
use serde::{Deserialize, Serialize};

/// Only a current, exhaustive action list can authorize an automatic pass.
/// An empty list also means a LAN guest is waiting for the next snapshot.
pub fn forced_pass(phase: Phase, actions: &[Action]) -> bool {
    !matches!(phase, Phase::CloseDiscard | Phase::GameOver) && actions == [Action::PassPriority]
}

/// Zone identifiers used in `GameEvent::CardMoved`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Zone {
    Deck,
    Hand,
    Battlefield,
    Stack,
    Discard,
    SetAside,
}

/// Structured event emitted by the engine so a graphical client can drive
/// animations, sound effects, and floating damage numbers without polling diffs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameEvent {
    CardMoved {
        player: PlayerId,
        card_id: String,
        from: Zone,
        to: Zone,
        permanent_id: Option<PermanentId>,
    },
    CardDrawn {
        player: PlayerId,
        card_id: String,
    },
    LandPlayed {
        player: PlayerId,
        card_id: String,
        permanent_id: PermanentId,
    },
    PermanentTapped {
        permanent_id: PermanentId,
        tapped: bool,
    },
    PermanentEnteredPlay {
        player: PlayerId,
        card_id: String,
        permanent_id: PermanentId,
    },
    PermanentDestroyed {
        owner: PlayerId,
        card_id: String,
        permanent_id: PermanentId,
        was_soldier: bool,
    },
    DamageDealt {
        target_permanent: Option<PermanentId>,
        target_player: Option<PlayerId>,
        amount: u32,
        is_combat: bool,
    },
    DamageAttributed {
        source_player: PlayerId,
        source_card_id: String,
        target_player: Option<PlayerId>,
        target_permanent: Option<PermanentId>,
        amount: u32,
        is_combat: bool,
    },
    LifeChanged {
        player: PlayerId,
        delta: i32,
        new_life: i32,
    },
    TriggerFired {
        source_id: PermanentId,
        description: String,
    },
    StackPushed {
        controller: PlayerId,
        card_id: String,
    },
    StackResolved {
        controller: PlayerId,
        card_id: String,
    },
    SpellCountered {
        controller: PlayerId,
        card_id: String,
    },
    GearEquipped {
        gear_id: PermanentId,
        target_soldier: PermanentId,
    },
    CrystalStored {
        player: PlayerId,
        amount: u32,
        new_total: u32,
    },
    CrystalSpent {
        player: PlayerId,
        amount: u32,
        new_total: u32,
    },
    SpellAmplified {
        player: PlayerId,
        card_id: String,
    },
    TokenCreated {
        player: PlayerId,
        token_name: String,
        permanent_id: PermanentId,
    },
    CardDiscarded {
        player: PlayerId,
        card_id: String,
    },
    DeckShuffled {
        player: PlayerId,
    },
    TurnStarted {
        turn_number: u32,
        round: u32,
        active_player: PlayerId,
    },
    PhaseChanged {
        phase: Phase,
        active_player: PlayerId,
    },
    PriorityPassed {
        player: PlayerId,
    },
    TimeOfDayChanged {
        time_of_day: TimeOfDay,
    },
    CombatDeclared {
        attackers: Vec<PermanentId>,
        blockers: Vec<(PermanentId, PermanentId)>,
    },
    BoosterOpened {
        card_count: usize,
        highest_rarity: String,
    },
    LevelUp {
        new_level: u32,
    },
    TradeCompleted {
        trade_id: String,
        cards_exchanged: usize,
    },
    MatchEnded {
        winner: Option<PlayerId>,
    },
}

impl GameEvent {
    /// Returns one representative sample of EVERY `GameEvent` variant so client
    /// animation & SFX coverage tests fail if any variant is unmapped.
    pub fn all_sample_variants() -> Vec<GameEvent> {
        vec![
            GameEvent::CardMoved {
                player: PlayerId::P0,
                card_id: "0001".into(),
                from: Zone::Hand,
                to: Zone::Battlefield,
                permanent_id: Some(1),
            },
            GameEvent::CardDrawn {
                player: PlayerId::P0,
                card_id: "0001".into(),
            },
            GameEvent::LandPlayed {
                player: PlayerId::P0,
                card_id: "0005".into(),
                permanent_id: 1,
            },
            GameEvent::PermanentTapped {
                permanent_id: 1,
                tapped: true,
            },
            GameEvent::PermanentEnteredPlay {
                player: PlayerId::P0,
                card_id: "0001".into(),
                permanent_id: 2,
            },
            GameEvent::PermanentDestroyed {
                owner: PlayerId::P1,
                card_id: "0002".into(),
                permanent_id: 3,
                was_soldier: true,
            },
            GameEvent::DamageDealt {
                target_permanent: None,
                target_player: Some(PlayerId::P1),
                amount: 3,
                is_combat: true,
            },
            GameEvent::DamageAttributed {
                source_player: PlayerId::P0,
                source_card_id: "0001".into(),
                target_player: Some(PlayerId::P1),
                target_permanent: None,
                amount: 3,
                is_combat: true,
            },
            GameEvent::LifeChanged {
                player: PlayerId::P1,
                delta: -3,
                new_life: 17,
            },
            GameEvent::TriggerFired {
                source_id: 2,
                description: "ETB trigger".into(),
            },
            GameEvent::StackPushed {
                controller: PlayerId::P0,
                card_id: "0004".into(),
            },
            GameEvent::StackResolved {
                controller: PlayerId::P0,
                card_id: "0004".into(),
            },
            GameEvent::SpellCountered {
                controller: PlayerId::P1,
                card_id: "0004".into(),
            },
            GameEvent::GearEquipped {
                gear_id: 4,
                target_soldier: 2,
            },
            GameEvent::CrystalStored {
                player: PlayerId::P0,
                amount: 1,
                new_total: 1,
            },
            GameEvent::CrystalSpent {
                player: PlayerId::P0,
                amount: 1,
                new_total: 0,
            },
            GameEvent::SpellAmplified {
                player: PlayerId::P0,
                card_id: "0352".into(),
            },
            GameEvent::TokenCreated {
                player: PlayerId::P0,
                token_name: "Faerie".into(),
                permanent_id: 5,
            },
            GameEvent::CardDiscarded {
                player: PlayerId::P0,
                card_id: "0001".into(),
            },
            GameEvent::DeckShuffled {
                player: PlayerId::P0,
            },
            GameEvent::TurnStarted {
                turn_number: 1,
                round: 1,
                active_player: PlayerId::P0,
            },
            GameEvent::PhaseChanged {
                phase: Phase::BattleDeclareAttackers,
                active_player: PlayerId::P0,
            },
            GameEvent::PriorityPassed {
                player: PlayerId::P0,
            },
            GameEvent::TimeOfDayChanged {
                time_of_day: TimeOfDay::Night,
            },
            GameEvent::CombatDeclared {
                attackers: vec![2],
                blockers: vec![],
            },
            GameEvent::BoosterOpened {
                card_count: 14,
                highest_rarity: "Crown".into(),
            },
            GameEvent::LevelUp { new_level: 2 },
            GameEvent::TradeCompleted {
                trade_id: "t-1".into(),
                cards_exchanged: 2,
            },
            GameEvent::MatchEnded {
                winner: Some(PlayerId::P0),
            },
        ]
    }
}

/// Snapshot of a manual `TapForEssence` action so the player can undo it
/// before committing to a Spell, Soldier, Relic, or Ability (MTG Arena style).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManaTapUndo {
    pub player: PlayerId,
    pub permanent_id: PermanentId,
    pub added: Vec<(EssenceType, bool)>,
    pub self_damage: u32,
}

/// Configurable priority phase stops and full-control toggle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseStops {
    /// When true, never auto-pass — pause at every single priority window.
    pub full_control: bool,
    pub stop_first_build: bool,
    pub stop_battle: bool,
    pub stop_second_build: bool,
    pub stop_opponent_combat: bool,
}

impl Default for PhaseStops {
    fn default() -> Self {
        Self {
            full_control: false,
            stop_first_build: true,
            stop_battle: true,
            stop_second_build: false,
            stop_opponent_combat: false,
        }
    }
}

/// Configurable turn timer & burning-rope hook for timed matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnTimerConfig {
    /// Seconds of normal thinking time before the rope starts burning.
    pub normal_secs: u32,
    /// Seconds of rope burn time before automatic pass/forfeit.
    pub rope_secs: u32,
    /// Maximum banked timeout extensions (earned by finishing turns quickly).
    pub max_extensions: u8,
}

impl Default for TurnTimerConfig {
    fn default() -> Self {
        Self {
            normal_secs: 45,
            rope_secs: 30,
            max_extensions: 3,
        }
    }
}

/// Current status of the turn timer / rope for the UI to render.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TurnTimerStatus {
    Normal { secs_until_rope: u32 },
    Roping { remaining_secs: u32 },
    TimedOut,
}

/// Per-turn timer state tracked by the client or host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnTimerState {
    pub config: TurnTimerConfig,
    pub elapsed_secs: u32,
    pub extensions_remaining: u8,
}

impl TurnTimerState {
    pub fn new(config: TurnTimerConfig) -> Self {
        Self {
            config,
            elapsed_secs: 0,
            extensions_remaining: 1,
        }
    }

    /// Advance the timer by `delta_secs` and return its status for the rope HUD.
    pub fn tick(&mut self, delta_secs: u32) -> TurnTimerStatus {
        self.elapsed_secs = self.elapsed_secs.saturating_add(delta_secs);
        let total_limit = self.config.normal_secs + self.config.rope_secs;
        if self.elapsed_secs >= total_limit {
            if self.extensions_remaining > 0 {
                self.extensions_remaining -= 1;
                self.elapsed_secs = self.config.normal_secs; // Grant one full rope extension
                return TurnTimerStatus::Roping {
                    remaining_secs: self.config.rope_secs,
                };
            }
            return TurnTimerStatus::TimedOut;
        }
        if self.elapsed_secs >= self.config.normal_secs {
            TurnTimerStatus::Roping {
                remaining_secs: total_limit - self.elapsed_secs,
            }
        } else {
            TurnTimerStatus::Normal {
                secs_until_rope: self.config.normal_secs - self.elapsed_secs,
            }
        }
    }

    /// Reset turn timer when the player takes a meaningful action or passes turn.
    pub fn reset_on_action(&mut self) {
        self.elapsed_secs = 0;
    }
}

impl GameState {
    /// Drain all queued animation events since the last frame.
    pub fn drain_events(&mut self) -> Vec<GameEvent> {
        std::mem::take(&mut self.events)
    }

    /// Highlight query: indices in `player`'s hand that can legally be played right now.
    pub fn playable_hand_indices(&self, db: &CardDatabase, player: PlayerId) -> Vec<usize> {
        if self.priority_player != player || self.is_over() {
            return vec![];
        }
        let mut playable = Vec::new();
        for (idx, cid) in self.player(player).hand.iter().enumerate() {
            let Some(def) = db.get(cid) else { continue };
            let can_play = match def.card_type {
                CardType::Land => self
                    .validate_action(db, &Action::PlayLand { hand_index: idx })
                    .is_ok(),
                CardType::Soldier | CardType::Relic => self
                    .candidate_targets_for_enters(db, player, &def.abilities)
                    .into_iter()
                    .any(|target| {
                        let action = if def.card_type == CardType::Soldier {
                            Action::PlaySoldier {
                                hand_index: idx,
                                target,
                            }
                        } else {
                            Action::PlayRelic {
                                hand_index: idx,
                                target,
                            }
                        };
                        self.validate_action(db, &action).is_ok()
                    }),
                CardType::Spell => (0..crate::engine::spell_modes(def)).any(|mode| {
                    let targets = self.valid_targets_for_hand_card(db, player, idx, mode);
                    let x = if def.cost.has_x { 1 } else { 0 };
                    targets.into_iter().any(|target| {
                        self.validate_action(
                            db,
                            &Action::CastSpell {
                                hand_index: idx,
                                chosen_x: x,
                                mode,
                                target,
                            },
                        )
                        .is_ok()
                    })
                }),
            };
            if can_play {
                playable.push(idx);
            }
        }
        playable
    }

    /// Highlight query: valid targets for a card in `player`'s hand.
    pub fn valid_targets_for_hand_card(
        &self,
        db: &CardDatabase,
        player: PlayerId,
        hand_index: usize,
        mode: usize,
    ) -> Vec<TargetChoice> {
        let Some(cid) = self.player(player).hand.get(hand_index) else {
            return vec![];
        };
        let Some(def) = db.get(cid) else {
            return vec![];
        };
        if def.card_type == CardType::Spell {
            self.candidate_targets_for_spell(db, player, def, mode)
        } else {
            self.candidate_targets_for_enters(db, player, &def.abilities)
        }
    }

    /// Highlight query: all Soldiers controlled by `player` that can legally attack right now.
    pub fn legal_attackers(&self, db: &CardDatabase, player: PlayerId) -> Vec<PermanentId> {
        self.permanents
            .iter()
            .filter(|p| {
                p.controller == player
                    && p.card_type == CardType::Soldier
                    && !p.tapped
                    && p.cant_attack_or_block_turns == 0
                    && (!p.summoning_sick || self.has_keyword(db, p.id, crate::card::Keyword::Rush))
            })
            .map(|p| p.id)
            .collect()
    }

    /// Highlight query: all Soldiers controlled by `defender` that can legally block `attacker_id`.
    pub fn legal_blockers_for_attacker(
        &self,
        db: &CardDatabase,
        defender: PlayerId,
        attacker_id: PermanentId,
    ) -> Vec<PermanentId> {
        self.permanents
            .iter()
            .filter(|p| {
                p.controller == defender
                    && p.card_type == CardType::Soldier
                    && !p.tapped
                    && p.cant_attack_or_block_turns == 0
                    && !p.cant_block_this_turn
                    && self.validate_block_pair(db, p.id, attacker_id).is_ok()
            })
            .map(|p| p.id)
            .collect()
    }

    /// Auto-tap mana solver preview: returns the exact `PermanentId`s that would be
    /// tapped to pay for `hand_index` (so the client can glow-highlight those Lands on hover!).
    pub fn preview_auto_tap_for_hand_card(
        &self,
        db: &CardDatabase,
        player: PlayerId,
        hand_index: usize,
        chosen_x: u32,
    ) -> Option<Vec<PermanentId>> {
        let cid = self.player(player).hand.get(hand_index)?;
        let def = db.get(cid)?;
        let is_spell = def.card_type == CardType::Spell;
        let discount = if is_spell {
            self.player(player).next_spell_discount
        } else {
            0
        };
        let taps = self.plan_payment(db, player, &def.cost, chosen_x, is_spell, discount)?;
        Some(taps.into_iter().map(|(pid, _, _)| pid).collect())
    }

    /// Smart auto-pass decision for MTG Arena-style smooth pacing.
    ///
    /// Returns `true` if the client should automatically submit `Action::PassPriority`
    /// for `player` given their `PhaseStops` configuration.
    pub fn should_auto_pass(
        &self,
        db: &CardDatabase,
        player: PlayerId,
        stops: &PhaseStops,
    ) -> bool {
        if self.priority_player != player || self.is_over() || stops.full_control {
            return false;
        }
        if self.phase == Phase::CloseDiscard {
            return false;
        }
        // Always stop if the player explicitly set a stop on this phase
        if player == self.active_player {
            match self.phase {
                Phase::FirstBuild if stops.stop_first_build => return false,
                Phase::BattleDeclareAttackers
                    if stops.stop_battle && !self.legal_attackers(db, player).is_empty() =>
                {
                    return false
                }
                Phase::SecondBuild if stops.stop_second_build => return false,
                _ => {}
            }
        } else if matches!(self.phase, Phase::BattleDeclareBlockers) {
            // Stop for blockers if defender has any legal blocker, or explicit opponent combat stop
            if stops.stop_opponent_combat {
                return false;
            }
            let has_blocker = self
                .combat
                .attackers
                .iter()
                .any(|&a| !self.legal_blockers_for_attacker(db, player, a).is_empty());
            if has_blocker {
                return false;
            }
        }
        // Auto-pass whenever the only legal action is PassPriority
        forced_pass(self.phase, &self.legal_actions(db))
    }
}
