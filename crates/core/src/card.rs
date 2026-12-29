//! Card definitions and JSON database loader.
//!
//! `CardDatabase::from_json` parses all 1,000 cards from `cards.json` and
//! compiles every card's `rules_text` and `keywords` into structured
//! `CardAbilities`. Loading fails loudly if any card has unrecognized text.

use crate::ability::CardAbilities;
use crate::rules_parser::{compile_card_abilities, RuleParseError};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

/// The five primary factions plus Colorless.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Faction {
    Verdant,
    Frost,
    Shadow,
    Ember,
    Dawn,
    Colorless,
}

impl Faction {
    /// The five colored factions (excluding Colorless).
    pub const FIVE: [Faction; 5] = [
        Faction::Verdant,
        Faction::Frost,
        Faction::Shadow,
        Faction::Ember,
        Faction::Dawn,
    ];

    /// Parse a single faction name.
    pub fn parse_single(s: &str) -> Option<Self> {
        match s.trim() {
            "Verdant" => Some(Faction::Verdant),
            "Frost" => Some(Faction::Frost),
            "Shadow" => Some(Faction::Shadow),
            "Ember" => Some(Faction::Ember),
            "Dawn" => Some(Faction::Dawn),
            "Colorless" => Some(Faction::Colorless),
            _ => None,
        }
    }

    /// Basic Land name associated with this faction.
    pub fn basic_land_name(self) -> Option<&'static str> {
        match self {
            Faction::Verdant => Some("Forest"),
            Faction::Frost => Some("Lands of Ice"),
            Faction::Shadow => Some("Shadow Lands"),
            Faction::Ember => Some("Sand Dunes"),
            Faction::Dawn => Some("Green Plains"),
            Faction::Colorless => None,
        }
    }

    /// Corresponding Essence type for this faction.
    pub fn essence_type(self) -> EssenceType {
        match self {
            Faction::Verdant => EssenceType::Verdant,
            Faction::Frost => EssenceType::Frost,
            Faction::Shadow => EssenceType::Shadow,
            Faction::Ember => EssenceType::Ember,
            Faction::Dawn => EssenceType::Dawn,
            Faction::Colorless => EssenceType::Neutral,
        }
    }
}

/// Types of Essence (mana) produced by Lands and Relics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EssenceType {
    Verdant,
    Frost,
    Shadow,
    Ember,
    Dawn,
    Neutral,
}

impl EssenceType {
    pub fn from_pip_char(c: &str) -> Option<Self> {
        match c.trim() {
            "V" | "Verdant" => Some(EssenceType::Verdant),
            "F" | "Frost" => Some(EssenceType::Frost),
            "S" | "Shadow" => Some(EssenceType::Shadow),
            "E" | "Ember" => Some(EssenceType::Ember),
            "D" | "Dawn" => Some(EssenceType::Dawn),
            "Neutral" => Some(EssenceType::Neutral),
            _ => None,
        }
    }
}

/// One colored or hybrid pip in a card's Essence cost (e.g., `E` or `V/S`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CostPip {
    Single(EssenceType),
    Hybrid(EssenceType, EssenceType),
}

impl CostPip {
    pub fn parse(raw: &str) -> Result<Self, CardLoadError> {
        if let Some((a, b)) = raw.split_once('/') {
            let ea = EssenceType::from_pip_char(a)
                .ok_or_else(|| CardLoadError::InvalidPip(raw.to_string()))?;
            let eb = EssenceType::from_pip_char(b)
                .ok_or_else(|| CardLoadError::InvalidPip(raw.to_string()))?;
            Ok(CostPip::Hybrid(ea, eb))
        } else {
            let e = EssenceType::from_pip_char(raw)
                .ok_or_else(|| CardLoadError::InvalidPip(raw.to_string()))?;
            Ok(CostPip::Single(e))
        }
    }

    pub fn satisfied_by(&self, essence: EssenceType) -> bool {
        match *self {
            CostPip::Single(req) => essence == req,
            CostPip::Hybrid(a, b) => essence == a || essence == b,
        }
    }
}

/// Essence cost to play a non-Land card.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    pub generic: u32,
    pub pips: Vec<CostPip>,
    pub has_x: bool,
}

impl Cost {
    /// Total Essence cost (counting `X` as `chosen_x`, or 1 when `chosen_x == 0` and `has_x`).
    pub fn total(&self, chosen_x: u32) -> u32 {
        let x_val = if self.has_x { chosen_x.max(1) } else { 0 };
        self.generic + (self.pips.len() as u32) + x_val
    }
}

/// Primary card type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CardType {
    Land,
    Soldier,
    Spell,
    Relic,
}

/// Spell timing subtype.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpellKind {
    /// Cast only during your own Build phases when the stack is empty.
    Deed,
    /// Cast during any response window, including on the opponent's turn.
    Reply,
}

/// Relic functional subtype.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RelicKind {
    Tool,
    Gear,
    Ward,
}

/// Card rarity tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Rarity {
    Basic,
    Folk,
    Choice,
    Renowned,
    Crown,
}

/// The 12 official combat/utility keywords from the design spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Keyword {
    Skyborne,
    Lookout,
    Vanguard,
    Twinblow,
    Rush,
    Siphon,
    Overwhelm,
    Duelist,
    Nightveil,
    Nimble,
    Mend,
    Bulwark,
}

impl Keyword {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "Skyborne" => Some(Keyword::Skyborne),
            "Lookout" => Some(Keyword::Lookout),
            "Vanguard" => Some(Keyword::Vanguard),
            "Twinblow" => Some(Keyword::Twinblow),
            "Rush" => Some(Keyword::Rush),
            "Siphon" => Some(Keyword::Siphon),
            "Overwhelm" => Some(Keyword::Overwhelm),
            "Duelist" => Some(Keyword::Duelist),
            "Nightveil" => Some(Keyword::Nightveil),
            "Nimble" => Some(Keyword::Nimble),
            "Mend" => Some(Keyword::Mend),
            "Bulwark" => Some(Keyword::Bulwark),
            _ => None,
        }
    }
}

/// Supply economy metadata embedded at the top level of `cards.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SupplyEconomySpec {
    pub target_years_per_set: u32,
    pub assumed_hours_per_day: f64,
    pub minutes_per_booster: u32,
    pub cards_per_booster: u32,
    pub slot_odds: HashMap<String, f64>,
    pub one_time_boosters: u32,
    pub one_time_direct_cards: HashMap<String, u32>,
}

/// A fully validated, compiled card definition ready for the rules engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardDef {
    pub id: String,
    pub name: String,
    /// One faction for mono/colorless cards, or two factions for dual-faction cards.
    pub factions: Vec<Faction>,
    pub card_type: CardType,
    pub subtypes: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub spell_kind: Option<SpellKind>,
    pub relic_kind: Option<RelicKind>,
    pub rarity: Rarity,
    pub cost: Cost,
    pub attack: Option<i32>,
    pub health: Option<i32>,
    pub keywords: Vec<Keyword>,
    pub rules_text: String,
    pub legendary: bool,
    pub equip_cost: Option<u32>,
    /// Per-device mint supply cap (`None` for Basic Lands, which are unlimited).
    pub supply_cap: Option<u32>,
    /// Per-device ownership cap (`supply_cap + 20`; `None` for Basic Lands).
    pub ownership_cap: Option<u32>,
    /// Max copies allowed in a 40-card deck (`None` for Basic Lands).
    pub deck_limit: Option<u32>,
    /// Structured, data-driven abilities compiled from `rules_text` and `keywords`.
    pub abilities: CardAbilities,
}

impl CardDef {
    pub fn is_faction(&self, f: Faction) -> bool {
        self.factions.contains(&f)
    }

    pub fn has_subtype(&self, sub: &str) -> bool {
        self.subtypes.iter().any(|s| s.eq_ignore_ascii_case(sub))
    }

    pub fn has_keyword(&self, kw: Keyword) -> bool {
        self.keywords.contains(&kw)
    }

    pub fn is_basic_land(&self) -> bool {
        self.card_type == CardType::Land && self.rarity == Rarity::Basic
    }

    pub fn is_reply(&self) -> bool {
        self.card_type == CardType::Spell && self.spell_kind == Some(SpellKind::Reply)
    }

    pub fn is_gear(&self) -> bool {
        self.card_type == CardType::Relic && self.relic_kind == Some(RelicKind::Gear)
    }
}

/// Errors returned when loading or compiling `cards.json`.
#[derive(Debug, Error)]
pub enum CardLoadError {
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Unknown faction '{0}' on card #{1}")]
    UnknownFaction(String, String),
    #[error("Invalid cost pip '{0}'")]
    InvalidPip(String),
    #[error("Unknown keyword '{0}' on card #{1}")]
    UnknownKeyword(String, String),
    #[error("Duplicate card ID '{0}'")]
    DuplicateId(String),
    #[error("Rule compilation failed: {0}")]
    RuleParse(#[from] RuleParseError),
}

// Raw serde structs matching `cards.json` schema v1.1.
#[derive(Debug, Deserialize)]
struct RawCardFile {
    pub schema_version: String,
    pub set: String,
    pub supply_economy: SupplyEconomySpec,
    pub cards: Vec<RawCard>,
}

#[derive(Debug, Deserialize)]
struct RawCost {
    pub generic: u32,
    pub pips: Vec<String>,
    pub x: bool,
}

#[derive(Debug, Deserialize)]
struct RawCard {
    pub id: String,
    pub name: String,
    pub faction: String,
    #[serde(rename = "type")]
    pub card_type: CardType,
    pub subtypes: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub rarity: Rarity,
    pub cost: Option<RawCost>,
    pub attack: Option<i32>,
    pub health: Option<i32>,
    pub keywords: Vec<String>,
    pub rules_text: String,
    pub legendary: bool,
    pub equip_cost: Option<u32>,
    pub supply_cap: Option<u32>,
    pub ownership_cap: Option<u32>,
    pub deck_limit: Option<u32>,
}

/// In-memory collection of all compiled cards for a set.
#[derive(Debug, Clone)]
pub struct CardDatabase {
    pub schema_version: String,
    pub set_name: String,
    pub supply_economy: SupplyEconomySpec,
    cards: Vec<CardDef>,
    by_id: HashMap<String, usize>,
    by_name: HashMap<String, usize>,
}

impl CardDatabase {
    /// Load and compile every card from a `cards.json` string.
    ///
    /// Fails if any card has an unrecognized keyword or any sentence in
    /// `rules_text` cannot be compiled into a structured `CardAbilities` entry.
    pub fn from_json(json_str: &str) -> Result<Self, CardLoadError> {
        let raw: RawCardFile = serde_json::from_str(json_str)?;
        let mut cards = Vec::with_capacity(raw.cards.len());
        let mut by_id = HashMap::with_capacity(raw.cards.len());
        let mut by_name = HashMap::with_capacity(raw.cards.len());

        for rc in raw.cards {
            if by_id.contains_key(&rc.id) {
                return Err(CardLoadError::DuplicateId(rc.id));
            }
            let factions: Vec<Faction> = rc
                .faction
                .split_whitespace()
                .map(|part| {
                    Faction::parse_single(part).ok_or_else(|| {
                        CardLoadError::UnknownFaction(rc.faction.clone(), rc.id.clone())
                    })
                })
                .collect::<Result<_, _>>()?;

            let cost = match rc.cost {
                Some(c) => Cost {
                    generic: c.generic,
                    pips: c
                        .pips
                        .iter()
                        .map(|p| CostPip::parse(p))
                        .collect::<Result<_, _>>()?,
                    has_x: c.x,
                },
                None => Cost::default(),
            };

            let keywords: Vec<Keyword> = rc
                .keywords
                .iter()
                .map(|k| {
                    Keyword::parse(k)
                        .ok_or_else(|| CardLoadError::UnknownKeyword(k.clone(), rc.id.clone()))
                })
                .collect::<Result<_, _>>()?;

            let spell_kind = if rc.card_type == CardType::Spell {
                if rc.subtypes.iter().any(|s| s == "Reply") {
                    Some(SpellKind::Reply)
                } else {
                    Some(SpellKind::Deed)
                }
            } else {
                None
            };

            let relic_kind = if rc.card_type == CardType::Relic {
                if rc.subtypes.iter().any(|s| s == "Gear") {
                    Some(RelicKind::Gear)
                } else if rc.subtypes.iter().any(|s| s == "Ward") {
                    Some(RelicKind::Ward)
                } else {
                    Some(RelicKind::Tool)
                }
            } else {
                None
            };

            let abilities =
                compile_card_abilities(&rc.id, &rc.name, rc.card_type, &keywords, &rc.rules_text)?;

            let idx = cards.len();
            by_id.insert(rc.id.clone(), idx);
            by_name.insert(rc.name.clone(), idx);
            cards.push(CardDef {
                id: rc.id,
                name: rc.name,
                factions,
                card_type: rc.card_type,
                subtypes: rc.subtypes,
                tags: rc.tags,
                spell_kind,
                relic_kind,
                rarity: rc.rarity,
                cost,
                attack: rc.attack,
                health: rc.health,
                keywords,
                rules_text: rc.rules_text,
                legendary: rc.legendary,
                equip_cost: rc.equip_cost,
                supply_cap: rc.supply_cap,
                ownership_cap: rc.ownership_cap,
                deck_limit: rc.deck_limit,
                abilities,
            });
        }

        Ok(Self {
            schema_version: raw.schema_version,
            set_name: raw.set,
            supply_economy: raw.supply_economy,
            cards,
            by_id,
            by_name,
        })
    }

    pub fn all(&self) -> &[CardDef] {
        &self.cards
    }

    pub fn len(&self) -> usize {
        self.cards.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&CardDef> {
        self.by_id.get(id).map(|&i| &self.cards[i])
    }

    pub fn get_by_name(&self, name: &str) -> Option<&CardDef> {
        self.by_name.get(name).map(|&i| &self.cards[i])
    }

    pub fn basic_land_for(&self, faction: Faction) -> Option<&CardDef> {
        let name = faction.basic_land_name()?;
        self.get_by_name(name)
    }
}
