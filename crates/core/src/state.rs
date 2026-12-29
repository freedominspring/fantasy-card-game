//! Game state, actions, stack items, and serializable replay logs.

use crate::card::{CardType, EssenceType, Faction, Keyword};
use crate::rng::GameRng;
use crate::ux::{GameEvent, ManaTapUndo};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Identifies one of the two players in a duel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerId {
    P0 = 0,
    P1 = 1,
}

impl PlayerId {
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn opponent(self) -> Self {
        match self {
            PlayerId::P0 => PlayerId::P1,
            PlayerId::P1 => PlayerId::P0,
        }
    }
}

/// Unique runtime ID for a permanent on the battlefield.
pub type PermanentId = u64;

/// Day or Night state, updated during each Ready phase (or by spells like Dark Night).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeOfDay {
    Day,
    Night,
}

/// Turn phases from the design spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    FirstBuild,
    BattleDeclareAttackers,
    BattleDeclareBlockers,
    SecondBuild,
    CloseDiscard,
    GameOver,
}

/// Final outcome of a completed match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameResult {
    Winner(PlayerId),
    Draw,
}

/// Essence currently floating in a player's pool (empties between phases/turns).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EssencePool {
    pub verdant: u32,
    pub frost: u32,
    pub shadow: u32,
    pub ember: u32,
    pub dawn: u32,
    pub neutral: u32,
    /// Neutral Essence that can only be spent on Spells (e.g. Orb of Power, Scribe's Astrolabe).
    pub spell_only_neutral: u32,
}

impl EssencePool {
    pub fn add(&mut self, et: EssenceType, amount: u32, spell_only: bool) {
        if spell_only && et == EssenceType::Neutral {
            self.spell_only_neutral += amount;
            return;
        }
        match et {
            EssenceType::Verdant => self.verdant += amount,
            EssenceType::Frost => self.frost += amount,
            EssenceType::Shadow => self.shadow += amount,
            EssenceType::Ember => self.ember += amount,
            EssenceType::Dawn => self.dawn += amount,
            EssenceType::Neutral => self.neutral += amount,
        }
    }

    pub fn get(&self, et: EssenceType) -> u32 {
        match et {
            EssenceType::Verdant => self.verdant,
            EssenceType::Frost => self.frost,
            EssenceType::Shadow => self.shadow,
            EssenceType::Ember => self.ember,
            EssenceType::Dawn => self.dawn,
            EssenceType::Neutral => self.neutral,
        }
    }

    pub fn spend_one(&mut self, et: EssenceType) -> bool {
        let slot = match et {
            EssenceType::Verdant => &mut self.verdant,
            EssenceType::Frost => &mut self.frost,
            EssenceType::Shadow => &mut self.shadow,
            EssenceType::Ember => &mut self.ember,
            EssenceType::Dawn => &mut self.dawn,
            EssenceType::Neutral => &mut self.neutral,
        };
        if *slot > 0 {
            *slot -= 1;
            true
        } else {
            false
        }
    }

    pub fn total(&self, is_spell: bool) -> u32 {
        self.verdant
            + self.frost
            + self.shadow
            + self.ember
            + self.dawn
            + self.neutral
            + if is_spell { self.spell_only_neutral } else { 0 }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// A permanent currently on the battlefield (Land, Soldier, Relic, or Token).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permanent {
    pub id: PermanentId,
    /// Card definition ID (empty string for pure tokens).
    pub card_id: String,
    pub name: String,
    pub owner: PlayerId,
    pub controller: PlayerId,
    pub card_type: CardType,
    pub factions: Vec<Faction>,
    pub subtypes: Vec<String>,
    pub is_token: bool,
    pub legendary: bool,
    pub base_attack: i32,
    pub base_health: i32,
    pub keywords: Vec<Keyword>,
    /// Damage currently marked on this Soldier (cleared in Close phase).
    pub damage: i32,
    pub tapped: bool,
    /// True on the turn this permanent entered play (blocks attacking/tapping unless Rush).
    pub summoning_sick: bool,
    /// If true, skips readying during its controller's next Ready phase.
    pub skip_next_ready: bool,
    /// Number of upcoming turns this soldier cannot attack or block (e.g., Faerie Love Spell).
    pub cant_attack_or_block_turns: u8,
    pub cant_block_this_turn: bool,
    /// Temporary end-of-turn stat and keyword buffs.
    pub temp_attack: i32,
    pub temp_health: i32,
    pub temp_keywords: Vec<Keyword>,
    /// Prevents this soldier from dealing combat damage this turn.
    pub combat_damage_prevented: bool,
    /// For Gear: which Soldier it is currently attached to.
    pub attached_to: Option<PermanentId>,
    /// For Wards that set aside an enemy soldier until this Ward leaves play.
    pub set_aside_card: Option<(String, PlayerId, bool)>,
    /// Whether Mend has already been used this turn.
    pub mend_used_this_turn: bool,
    /// Whether once-per-turn triggers on this permanent have fired this turn.
    pub opt_trigger_used: bool,
    /// Whether Twilight's once-per-match survival replacement has already fired.
    pub survival_used: bool,
}

/// One player's zones and per-turn counters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerState {
    pub id: PlayerId,
    pub life: i32,
    pub deck: Vec<String>,
    pub hand: Vec<String>,
    pub discard: Vec<String>,
    pub essence: EssencePool,
    pub lands_played_this_turn: u32,
    pub next_spell_discount: u32,
    pub prevent_next_damage: u32,
    pub prevent_all_friendly_combat_damage: bool,
    /// Tracks whether once-per-turn relic trigger fired for this player.
    pub relic_played_this_turn: bool,
    /// Stored Crystal charges (default max 3; raised to 4 by Prismatic Hourglass).
    pub crystals: u32,
    pub prevent_all_player_damage_this_turn: bool,
    pub stored_crystal_bonus_used: bool,
}

impl PlayerState {
    pub fn new(id: PlayerId, deck: Vec<String>) -> Self {
        Self {
            id,
            life: 20,
            deck,
            hand: Vec::new(),
            discard: Vec::new(),
            essence: EssencePool::default(),
            lands_played_this_turn: 0,
            next_spell_discount: 0,
            prevent_next_damage: 0,
            prevent_all_friendly_combat_damage: false,
            relic_played_this_turn: false,
            crystals: 0,
            prevent_all_player_damage_this_turn: false,
            stored_crystal_bonus_used: false,
        }
    }
}

/// Target selection passed with an Action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetChoice {
    None,
    Permanent(PermanentId),
    Player(PlayerId),
    TwoPermanents(PermanentId, PermanentId),
    DiscardIndex(usize),
    ThreePermanents(PermanentId, PermanentId, PermanentId),
}

/// An item waiting on the LIFO response stack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackItem {
    pub controller: PlayerId,
    pub card_id: String,
    pub chosen_x: u32,
    pub mode: usize,
    pub target: TargetChoice,
}

/// Public combat damage after prevention. Preserve the source even if it dies
/// or combat is cleared before the next frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerHit {
    pub source: PermanentId,
    pub card_id: String,
    pub name: String,
    pub defender: PlayerId,
    pub amount: u32,
}

/// Pending combat state during the Battle phase.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatState {
    /// Attacking soldier IDs declared by the active player.
    pub attackers: Vec<PermanentId>,
    /// Pairs of `(blocker_id, attacker_id)` declared by the defending player.
    pub blockers: Vec<(PermanentId, PermanentId)>,
}

/// Every player action accepted by the authoritative rules engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    /// Play a Land card from hand (`hand_index`).
    PlayLand { hand_index: usize },
    /// Explicitly tap a permanent for its Essence ability (`option_index` for multi-choice lands).
    TapForEssence {
        permanent_id: PermanentId,
        option_index: usize,
        any_choice: Option<EssenceType>,
    },
    /// Play a Soldier card from hand.
    PlaySoldier {
        hand_index: usize,
        target: TargetChoice,
    },
    /// Play a Relic card from hand.
    PlayRelic {
        hand_index: usize,
        target: TargetChoice,
    },
    /// Cast a Spell (Deed or Reply) from hand.
    CastSpell {
        hand_index: usize,
        chosen_x: u32,
        mode: usize,
        target: TargetChoice,
    },
    /// Attach a Gear permanent you control to a Soldier you control.
    EquipGear {
        gear_id: PermanentId,
        soldier_id: PermanentId,
    },
    /// Activate a non-Essence ability on a permanent you control.
    ActivateAbility {
        permanent_id: PermanentId,
        ability_index: usize,
        target: TargetChoice,
    },
    /// Activate a Soldier's `Mend N` ability to clear all damage.
    ActivateMend { permanent_id: PermanentId },
    /// Declare attacking Soldiers during `BattleDeclareAttackers`.
    DeclareAttackers { attackers: Vec<PermanentId> },
    /// Declare blocking assignments `(blocker_id, attacker_id)` during `BattleDeclareBlockers`.
    DeclareBlockers {
        assignments: Vec<(PermanentId, PermanentId)>,
    },
    /// Pass priority (advances phase, resolves top of stack, or ends turn).
    PassPriority,
    /// Discard a card during `CloseDiscard` when hand > 7 cards.
    DiscardCard { hand_index: usize },
    /// Undo the most recent manual `TapForEssence` before committing to a spell/ability.
    UndoManaTap,
    /// Bulk combat action: attack with every legally eligible Soldier (MTG Arena style).
    AttackWithAll,
    /// Bulk combat action: declare zero blockers and proceed straight to damage.
    NoBlocks,
    /// Immediately concede the match.
    Concede,
}

/// Serializable entry in the match action log (for replays and network audit logs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionLogEntry {
    pub seq: u64,
    pub turn: u32,
    pub phase: Phase,
    pub actor: PlayerId,
    pub action: Action,
}

/// Rule violations returned when an illegal action is submitted to the engine.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RuleViolation {
    #[error("Game is already over")]
    GameOver,
    #[error("Invalid hand index {0}")]
    InvalidHandIndex(usize),
    #[error("Wrong card type for this action")]
    WrongCardType,
    #[error("Action is not legal during phase {0:?}")]
    IllegalTiming(Phase),
    #[error("Cannot act while the response stack is non-empty")]
    StackNotEmpty,
    #[error("You may only play one Land per turn")]
    LandLimitReached,
    #[error("Insufficient Essence to pay cost")]
    InsufficientEssence,
    #[error("You already control a Legend named '{0}'")]
    DuplicateLegend(String),
    #[error("Permanent {0} not found or not controlled by you")]
    InvalidPermanent(PermanentId),
    #[error("Permanent {0} is already tapped")]
    AlreadyTapped(PermanentId),
    #[error("Soldier {0} cannot attack or tap on the turn it enters play without Rush")]
    SummoningSickness(PermanentId),
    #[error("Soldier {0} cannot attack or block right now")]
    CantAttackOrBlock(PermanentId),
    #[error("Gear {0} is not a Gear or target Soldier already bears 2 Gear")]
    IllegalEquip(PermanentId),
    #[error("Illegal block assignment: {0}")]
    IllegalBlock(String),
    #[error("Illegal target for spell or ability: {0}")]
    IllegalTarget(String),
    #[error("Invalid X value (must be at least 1)")]
    InvalidXValue,
    #[error("Mend already used this turn or soldier has no damage")]
    IllegalMend,
    #[error("Ability index {0} is out of range")]
    InvalidAbilityIndex(usize),
    #[error("Duplicate attacker or blocker in combat declaration")]
    DuplicateCombatant,
    #[error("No manual mana tap available to undo")]
    NothingToUndo,
    #[error("Ability requires having 0 Crystal")]
    RequiresNoCrystals,
}

/// Complete, serializable authoritative state of a two-player duel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameState {
    pub players: [PlayerState; 2],
    pub permanents: Vec<Permanent>,
    pub next_permanent_id: PermanentId,
    /// Full round number (1, 2, 3, ...; increments after both players take a turn).
    pub round: u32,
    /// Total turns taken (1-based).
    pub turn_number: u32,
    pub active_player: PlayerId,
    pub priority_player: PlayerId,
    pub phase: Phase,
    pub time_of_day: TimeOfDay,
    pub night_forced_until_eot: bool,
    pub stack: Vec<StackItem>,
    pub combat: CombatState,
    /// Only hits from the most recently accepted action, in resolution order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_hits: Vec<PlayerHit>,
    pub result: Option<GameResult>,
    pub rng: GameRng,
    pub log: Vec<ActionLogEntry>,
    /// Uncommitted manual mana taps that can be undone via `Action::UndoManaTap`.
    pub pending_mana_taps: Vec<ManaTapUndo>,
    /// Structured animation event stream drained by the graphical client.
    pub events: Vec<GameEvent>,
    /// Complete append-only event history for post-match `MatchStats` computation.
    pub event_history: Vec<GameEvent>,
}

impl GameState {
    /// Record a `GameEvent` into both the live animation queue and the full match history.
    pub fn emit_event(&mut self, ev: GameEvent) {
        self.event_history.push(ev.clone());
        self.events.push(ev);
    }

    pub fn player(&self, id: PlayerId) -> &PlayerState {
        &self.players[id.index()]
    }

    pub fn player_mut(&mut self, id: PlayerId) -> &mut PlayerState {
        &mut self.players[id.index()]
    }

    pub fn permanent(&self, id: PermanentId) -> Option<&Permanent> {
        self.permanents.iter().find(|p| p.id == id)
    }

    pub fn permanent_mut(&mut self, id: PermanentId) -> Option<&mut Permanent> {
        self.permanents.iter_mut().find(|p| p.id == id)
    }

    pub fn is_over(&self) -> bool {
        self.result.is_some()
    }
}
