//! Structured, data-driven card ability model.
//!
//! Every card's `rules_text` and `keywords` are compiled into `CardAbilities`
//! when the card database is loaded. The rules engine executes these structured
//! abilities directly — no card text is ever ignored or hard-coded by card ID.

use crate::card::{EssenceType, Faction, Keyword};
use serde::{Deserialize, Serialize};

/// All compiled rules behavior for a single card definition.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardAbilities {
    /// Whether (and under what condition) this permanent enters play tapped.
    pub enters_tapped: EntersTappedRule,
    /// If the card has `Mend N`, stores `Some(N)`.
    pub mend: Option<u32>,
    /// Continuous static modifiers active while this permanent is in play.
    pub static_mods: Vec<StaticModifier>,
    /// Triggered abilities that fire automatically on game events.
    pub triggers: Vec<TriggeredAbility>,
    /// Activated abilities (including Land Essence taps and Relic break effects).
    pub activated: Vec<ActivatedAbility>,
    /// One-shot effects executed when a Spell resolves.
    pub spell_effects: Vec<Effect>,
    /// Replacement effects (e.g., Twilight's first-destruction prevention).
    pub replacements: Vec<ReplacementEffect>,
}

/// Rules governing whether a Land or Soldier enters play tapped.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntersTappedRule {
    #[default]
    Ready,
    AlwaysTapped,
    TappedUnlessBasicLands(u32),
    TappedUnlessAnotherLand,
}

/// A dynamic integer value (either a fixed number or X chosen when casting).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValueExpr {
    Fixed(u32),
    ChosenX,
}

impl ValueExpr {
    pub fn eval(self, chosen_x: u32) -> u32 {
        match self {
            ValueExpr::Fixed(n) => n,
            ValueExpr::ChosenX => chosen_x,
        }
    }
}

/// Conditions checked by static modifiers, triggers, or conditional effects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Condition {
    Always,
    IsNight,
    ControlsLandsAtLeast(u32),
    ControlsSoldiersAtLeast(u32),
    ControlsRelicsAtLeast(u32),
    ControlsLandNamed(String),
    ControlsSubtype(String),
    ControlsOtherSubtype(String),
    BearsAnyGear,
    BearsNamedGear(String),
    IsAttacking,
    IsBlocking,
    BearerIsSubtype(String),
    OpponentMoreLife,
    OpponentMoreLifeOrHand,
    /// Forward-compatible condition for the upcoming Crystal mechanic.
    ControlsCrystalsAtLeast(u32),
    HasNoCrystals,
    CardInDiscard(String),
}

/// Filter selecting a group of Soldiers on the battlefield.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoldierFilter {
    AllFriendly,
    OtherFriendly,
    OtherAttackingFriendly,
    AllEnemies,
    AllEnemiesWithoutSkyborne,
    AllWithoutSkyborne,
    FriendlyFaction(Faction),
    OtherFriendlyFaction(Faction),
    OtherFriendlySubtypes(Vec<String>),
    FriendlySubtypes(Vec<String>),
}

/// Specifies what target(s) a Spell or ability requires.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetSpec {
    None,
    AnySoldier,
    EnemySoldier,
    FriendlySoldier,
    OtherFriendlySoldier,
    EnemySoldierMaxAttack(u32),
    SoldierMaxHealth(u32),
    SoldierMaxCost(u32),
    SoldierWithoutSkyborne,
    SoldierWithoutSkyborneMaxHealth(u32),
    ShadowSoldier,
    ShadowSoldierMaxAttack(u32),
    FriendlyShadowSoldier,
    SkyborneSoldier,
    TappedSoldier,
    AttackingSoldier,
    AttackingOrBlockingSoldier,
    OtherFriendlySubtypeSoldier(String),
    FriendlySubtypeSoldier(String),
    FriendlyLand,
    UpToEnemySoldiers(u32),
    NamedCardInDiscard(String),
    FriendlyFactionSoldier(Faction),
    SoldierOrPlayer,
    Opponent,
    Relic,
    NonBasicLand,
    ShadowSoldierOrRelic,
    DiscardFolkSoldier,
    DiscardSoldier,
    DiscardSubtype(String),
    UpToFriendlySoldiers(u32),
    /// Implicitly refers to the soldier that triggered an ability (e.g., blocked by Ice Stalker).
    TriggeringSoldier,
}

/// One option for a Land or Relic Essence-producing ability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EssenceOption {
    /// Essence types added (e.g. `[Verdant]` or `[Verdant, Dawn]`).
    pub add: Vec<EssenceChoice>,
    /// Self-damage taken when choosing this option (e.g., pain lands).
    pub self_damage: u32,
    /// If true, this Essence may only be spent on Spells.
    pub spell_only: bool,
}

/// A single unit of Essence added by an ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EssenceChoice {
    Fixed(EssenceType),
    AnyFaction,
}

/// Atomic game effects executed by Spells, triggers, and activated abilities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    GainLife(u32),
    LoseLife(u32),
    OpponentLoseLife(u32),
    EachOpponentLoseLife(u32),
    DealDamage {
        amount: ValueExpr,
        target: TargetSpec,
        /// Optional override damage if the target is a Shadow soldier.
        if_shadow_instead: Option<u32>,
        /// Also deal damage to the target's controller (e.g. "Deal N damage to its controller").
        also_damage_controller: u32,
    },
    DealDamageToTargetAndShadow {
        primary: u32,
        secondary_shadow: u32,
    },
    DealDamageToAll {
        amount: ValueExpr,
        filter: SoldierFilter,
        include_players: bool,
    },
    BuffTarget {
        target: TargetSpec,
        atk: i32,
        hp: i32,
        keyword: Option<Keyword>,
        /// Optional override bonus if the target has this subtype (e.g., Halfling Courage).
        alt_if_subtype: Option<(String, i32, i32)>,
    },
    BuffAll {
        filter: SoldierFilter,
        atk: i32,
        hp: i32,
        keyword: Option<Keyword>,
    },
    DebuffAllEnemies {
        atk: i32,
        hp: i32,
    },
    Destroy {
        target: TargetSpec,
    },
    ChooseOne {
        options: Vec<Vec<Effect>>,
    },
    ReturnToHand {
        target: TargetSpec,
    },
    SetAsideUntilLeaves {
        target: TargetSpec,
        return_tapped: bool,
    },
    TapTarget {
        target: TargetSpec,
        freeze: bool,
    },
    FreezeTarget(TargetSpec),
    PreventAttackOrBlock {
        target: TargetSpec,
    },
    PreventCombatDamageFromTarget {
        target: TargetSpec,
    },
    PreventNextDamage(u32),
    PreventAllFriendlyCombatDamage,
    ReadyTarget {
        target: TargetSpec,
    },
    ReadyAllFriendlySoldiers,
    DrawCards(u32),
    DiscardCards {
        target_opponent: bool,
        count: u32,
    },
    /// Look at top `count` cards; put `to_hand` into hand and rest on bottom (or top if `keep_on_top`).
    Scry {
        count: u32,
        to_hand: u32,
        keep_on_top: bool,
    },
    SearchBasicLand {
        count: u32,
        to_play_tapped: bool,
    },
    CreateTokens {
        count: u32,
        attack: i32,
        health: i32,
        faction: Faction,
        subtypes: Vec<String>,
        keywords: Vec<Keyword>,
        tapped: bool,
    },
    ReturnFromDiscard {
        target: TargetSpec,
        max_count: u32,
    },
    SetNightUntilEndOfTurn,
    AddEssence(Vec<EssenceOption>),
    NextSpellDiscount(u32),
    MoveGearFree {
        to_self: bool,
    },
    /// "When this is destroyed, you may pay N to return it to your hand."
    ReturnSelfToHandIfPaid(u32),
    /// "Once per turn, when another soldier dies, you may pay N to return a subtype from discard."
    PayToReturnFromDiscard {
        cost: u32,
        subtype: String,
    },
    /// Forward-compatible effect for the upcoming Crystal mechanic.
    GainCrystals(u32),
    /// Spend 1 Crystal when casting a Spell to also execute this bonus effect.
    Amplified(Box<Effect>),
    /// Override the preceding damage effect's amount if Amplified.
    AmplifiedDamageOverride(u32),
    /// Conditional effect: if `condition` holds execute `then_effects`, else `else_effects`.
    Conditional {
        condition: Condition,
        then_effects: Vec<Effect>,
        else_effects: Vec<Effect>,
    },
    /// Return a specific named card from discard (with optional fallback effects if absent).
    ReturnNamedFromDiscard {
        card_name: String,
        bonus_life: u32,
        fallback: Vec<Effect>,
    },
    /// Search deck for a named card or any card of a subtype, put into hand, shuffle.
    SearchNamedOrSubtype {
        card_name: String,
        subtype: String,
    },
    PreventAllDamageToPlayerThisTurn,
    PreventAttackUntilEndOfTurn {
        target: TargetSpec,
    },
    PreventBlockThisTurn {
        target: TargetSpec,
    },
    StoreConditionalOnShadow {
        if_shadow: u32,
        otherwise: u32,
    },
    IfTargetSubtypeGainLife {
        subtype: String,
        life: u32,
    },
}

/// Events that fire triggered abilities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerEvent {
    EntersPlay,
    LeavesPlay,
    Destroyed,
    OtherFriendlyDestroyed { once_per_turn: bool },
    StartOfTurn,
    SelfAttacks,
    FriendlyAttacksAlone,
    SelfAttacksWithAnother,
    FriendlyAttacks,
    SelfBlocks,
    BearerBlocksOrBlocked { hit_all_fighting: bool },
    DealsCombatDamageToPlayer,
    FriendlyFactionSoldierEnters(Faction),
    PlayRelic { once_per_turn: bool },
    EquipGear,
    FriendlySubtypeEnters { subtype: String, exclude_self: bool },
    BearerDealsCombatDamageToPlayer,
    PlayAmplifiedSpell,
    StoreCrystal { once_per_turn: bool },
}

/// A triggered ability attached to a permanent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggeredAbility {
    pub event: TriggerEvent,
    pub condition: Condition,
    pub effects: Vec<Effect>,
}

/// Cost required to activate an ability on a permanent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivatedCost {
    pub generic_essence: u32,
    pub tap: bool,
    pub break_self: bool,
    pub build_phase_only: bool,
    pub require_no_crystals: bool,
}

/// An activated ability on a Land, Soldier, or Relic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivatedAbility {
    pub cost: ActivatedCost,
    pub effects: Vec<Effect>,
}

/// Continuous static modifiers active while a permanent is in play.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StaticModifier {
    SelfStatBoost {
        condition: Condition,
        atk: i32,
        hp: i32,
        keyword: Option<Keyword>,
    },
    OtherFriendlyStatBoost {
        filter: SoldierFilter,
        atk: i32,
        hp: i32,
    },
    BearerStatBoost {
        condition: Condition,
        atk: i32,
        hp: i32,
        keyword: Option<Keyword>,
    },
    BearerShadowDamageReduction(u32),
    SelfNonCombatDamageReduction(u32),
    EquipCostReduction {
        amount: u32,
        min_cost: u32,
    },
    EnemyEntersTappedIfCostAtMost {
        max_cost: u32,
        require_land: String,
    },
    VanguardWhileBlocking,
    OtherFriendlyKeyword {
        filter: SoldierFilter,
        keyword: Keyword,
    },
    NightFriendlySubtypeBoost {
        subtype: String,
        atk: i32,
        hp: i32,
    },
    MaxCrystalCap(u32),
    AmplifiedSpellDiscount(u32),
}

/// Replacement effects that intercept a normal game event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplacementEffect {
    /// "The first time this soldier would be destroyed in a match, tap it and remove all damage instead."
    SurviveFirstDestruction,
}
