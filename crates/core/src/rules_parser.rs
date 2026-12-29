//! Data-driven compiler from card `rules_text` into structured `CardAbilities`.
//!
//! Every sentence of every card in `cards.json` must compile into a concrete
//! ability, trigger, modifier, or effect. If any sentence is unrecognized,
//! `compile_card_abilities` returns `Err(RuleParseError)` so no card text is
//! ever silently ignored.

use crate::ability::*;
use crate::card::{CardType, EssenceType, Faction, Keyword};
use thiserror::Error;

/// Error raised when a card's rules text cannot be compiled into structured abilities.
#[derive(Debug, Error)]
pub enum RuleParseError {
    #[error("Card #{card_id} ({card_name}) has unrecognized rule clause: '{clause}'")]
    UnrecognizedClause {
        card_id: String,
        card_name: String,
        clause: String,
    },
    #[error("Card #{card_id} ({card_name}) has Mend keyword without a 'Mend N.' value")]
    MissingMendValue { card_id: String, card_name: String },
}

/// Compile a card's `rules_text` and `keywords` into structured `CardAbilities`.
pub fn compile_card_abilities(
    card_id: &str,
    card_name: &str,
    card_type: CardType,
    keywords: &[Keyword],
    rules_text: &str,
) -> Result<CardAbilities, RuleParseError> {
    let mut out = CardAbilities::default();
    let trimmed = rules_text.trim();
    if trimmed.is_empty() {
        if keywords.contains(&Keyword::Mend) {
            return Err(RuleParseError::MissingMendValue {
                card_id: card_id.to_string(),
                card_name: card_name.to_string(),
            });
        }
        return Ok(out);
    }

    // Normalize the card's own name to "<SELF>" so templates are uniform.
    let mut norm = trimmed.replace(card_name, "<SELF>");
    if card_name == "Twilight the Black Cat" {
        norm = norm.replace("Twilight", "<SELF>");
    }

    // Split into sentences on ". " while keeping trailing period removed.
    let raw_sentences: Vec<String> = split_sentences(&norm);
    let mut i = 0;

    while i < raw_sentences.len() {
        let s = raw_sentences[i].as_str();
        let next = raw_sentences.get(i + 1).map(|x| x.as_str());

        // Handle two-sentence idioms first.
        if let Some(consumed) = try_parse_pair(s, next, card_type, &mut out) {
            i += consumed;
            continue;
        }

        // Parse single sentence.
        if parse_single_sentence(s, card_type, &mut out) {
            i += 1;
            continue;
        }

        return Err(RuleParseError::UnrecognizedClause {
            card_id: card_id.to_string(),
            card_name: card_name.to_string(),
            clause: s.to_string(),
        });
    }

    if keywords.contains(&Keyword::Mend) && out.mend.is_none() {
        return Err(RuleParseError::MissingMendValue {
            card_id: card_id.to_string(),
            card_name: card_name.to_string(),
        });
    }

    Ok(out)
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    let bytes = text.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        let ch = text[idx..].chars().next().unwrap();
        current.push(ch);
        idx += ch.len_utf8();
        if ch == '.' {
            let rest = &text[idx..];
            if rest.is_empty() || rest.starts_with(' ') {
                let cleaned = current.trim().trim_end_matches('.').trim().to_string();
                if !cleaned.is_empty() {
                    result.push(cleaned);
                }
                current.clear();
            }
        }
    }
    let cleaned = current.trim().trim_end_matches('.').trim().to_string();
    if !cleaned.is_empty() {
        result.push(cleaned);
    }
    result
}

/// Try to parse a 2-sentence idiom; returns `Some(2)` if both sentences were consumed.
fn try_parse_pair(
    s1: &str,
    s2: Option<&str>,
    card_type: CardType,
    out: &mut CardAbilities,
) -> Option<usize> {
    let s2 = s2?;

    // "Tap target enemy soldier. It doesn't become Ready during its controller's next Ready phase."
    if s1 == "Tap target enemy soldier"
        && s2 == "It doesn't become Ready during its controller's next Ready phase"
    {
        out.spell_effects.push(Effect::TapTarget {
            target: TargetSpec::EnemySoldier,
            freeze: true,
        });
        return Some(2);
    }

    // "Look at the top N cards of your deck. Put one into your hand and the rest on the bottom in any order."
    if let Some(n) = strip_prefix_suffix(s1, "Look at the top ", " cards of your deck")
        .and_then(|x| x.parse::<u32>().ok())
    {
        if s2 == "Put one into your hand and the rest on the bottom in any order" {
            out.spell_effects.push(Effect::Scry {
                count: n,
                to_hand: 1,
                keep_on_top: false,
            });
            return Some(2);
        }
    }

    // "Tap: Look at the top card of your deck. You may put it on the bottom of your deck."
    if s1 == "Tap: Look at the top card of your deck"
        && s2 == "You may put it on the bottom of your deck"
    {
        out.activated.push(ActivatedAbility {
            cost: ActivatedCost {
                tap: true,
                ..Default::default()
            },
            effects: vec![Effect::Scry {
                count: 1,
                to_hand: 0,
                keep_on_top: false,
            }],
        });
        return Some(2);
    }

    // "When <SELF> is destroyed, you may pay N. If you do, return it to your hand."
    if let Some(n) = strip_prefix_suffix(s1, "When <SELF> is destroyed, you may pay ", "")
        .and_then(|x| x.parse::<u32>().ok())
    {
        if s2 == "If you do, return it to your hand" {
            out.triggers.push(TriggeredAbility {
                event: TriggerEvent::Destroyed,
                condition: Condition::Always,
                effects: vec![Effect::ReturnSelfToHandIfPaid(n)],
            });
            return Some(2);
        }
    }

    // "Target soldier you control gets +A/+H until end of turn. If it is a Halfling, it gets +A2/+H2 instead."
    if let Some(rest) = s1.strip_prefix("Target soldier you control gets ") {
        if let Some(stat_str) = rest.strip_suffix(" until end of turn") {
            if let Some((a1, h1)) = parse_stat_pair(stat_str) {
                if let Some(alt_rest) = s2.strip_prefix("If it is a ") {
                    if let Some((sub, after)) = alt_rest.split_once(", it gets ") {
                        if let Some(alt_stat) = after.strip_suffix(" instead") {
                            if let Some((a2, h2)) = parse_stat_pair(alt_stat) {
                                out.spell_effects.push(Effect::BuffTarget {
                                    target: TargetSpec::FriendlySoldier,
                                    atk: a1,
                                    hp: h1,
                                    keyword: None,
                                    alt_if_subtype: Some((sub.to_string(), a2, h2)),
                                });
                                return Some(2);
                            }
                        }
                    }
                }
            }
        }
    }

    // "Choose X of 1 or more. Deal X damage to each soldier without Skyborne and to each player."
    if s1 == "Choose X of 1 or more"
        && s2 == "Deal X damage to each soldier without Skyborne and to each player"
    {
        out.spell_effects.push(Effect::DealDamageToAll {
            amount: ValueExpr::ChosenX,
            filter: SoldierFilter::AllWithoutSkyborne,
            include_players: true,
        });
        return Some(2);
    }

    // "Tap: Add 1 Neutral Essence. This Essence can be spent only on Spells."
    if s1 == "Tap: Add 1 Neutral Essence" && s2 == "This Essence can be spent only on Spells" {
        out.activated.push(ActivatedAbility {
            cost: ActivatedCost {
                tap: true,
                ..Default::default()
            },
            effects: vec![Effect::AddEssence(vec![EssenceOption {
                add: vec![EssenceChoice::Fixed(EssenceType::Neutral)],
                self_damage: 0,
                spell_only: true,
            }])],
        });
        return Some(2);
    }

    // "Tap: Move one Gear you control to another soldier you control without paying its Equip cost. Use only during your Build phases."
    if s1 == "Tap: Move one Gear you control to another soldier you control without paying its Equip cost"
        && s2 == "Use only during your Build phases"
    {
        out.activated.push(ActivatedAbility {
            cost: ActivatedCost {
                tap: true,
                build_phase_only: true,
                ..Default::default()
            },
            effects: vec![Effect::MoveGearFree { to_self: false }],
        });
        return Some(2);
    }

    // "<Effect>. Deal M damage to its controller."
    if let Some(m) = strip_prefix_suffix(s2, "Deal ", " damage to its controller")
        .and_then(|x| x.parse::<u32>().ok())
    {
        if let Some(mut effs) = parse_effect_list(s1) {
            if let Some(Effect::DealDamage {
                also_damage_controller,
                ..
            }) = effs.first_mut()
            {
                *also_damage_controller = m;
            } else {
                effs.push(Effect::DealDamage {
                    amount: ValueExpr::Fixed(m),
                    target: TargetSpec::Opponent,
                    if_shadow_instead: None,
                    also_damage_controller: 0,
                });
            }
            if card_type == CardType::Spell {
                out.spell_effects.extend(effs);
            }
            return Some(2);
        }
    }

    // "When <SELF> enters play, set aside target enemy soldier[ with Attack N or less]. When <SELF> leaves play, return that soldier to play [tapped ]under its owner's control."
    if s1.starts_with("When <SELF> enters play, set aside target enemy soldier")
        && s2.starts_with("When <SELF> leaves play, return that soldier to play")
    {
        let target = if let Some(n) = strip_prefix_suffix(
            s1,
            "When <SELF> enters play, set aside target enemy soldier with Attack ",
            " or less",
        )
        .and_then(|x| x.parse::<u32>().ok())
        {
            TargetSpec::EnemySoldierMaxAttack(n)
        } else {
            TargetSpec::EnemySoldier
        };
        let return_tapped = s2.contains("tapped");
        out.triggers.push(TriggeredAbility {
            event: TriggerEvent::EntersPlay,
            condition: Condition::Always,
            effects: vec![Effect::SetAsideUntilLeaves {
                target,
                return_tapped,
            }],
        });
        return Some(2);
    }

    // "Return target Faerie Love Spell from your discard pile to your hand and gain N life. If you don't, draw a card and gain M life."
    if let Some(n) = strip_prefix_suffix(
        s1,
        "Return target Faerie Love Spell from your discard pile to your hand and gain ",
        " life",
    )
    .and_then(|x| x.parse::<u32>().ok())
    {
        if let Some(m) = strip_prefix_suffix(s2, "If you don't, draw a card and gain ", " life")
            .and_then(|x| x.parse::<u32>().ok())
        {
            out.spell_effects.push(Effect::ReturnNamedFromDiscard {
                card_name: "Faerie Love Spell".into(),
                bonus_life: n,
                fallback: vec![Effect::DrawCards(1), Effect::GainLife(m)],
            });
            return Some(2);
        }
    }

    // "Tap: Store N. Use this ability only if you have no Crystal."
    if let Some(n) = s1
        .strip_prefix("Tap: Store ")
        .and_then(|x| x.parse::<u32>().ok())
    {
        if s2 == "Use this ability only if you have no Crystal" {
            out.activated.push(ActivatedAbility {
                cost: ActivatedCost {
                    tap: true,
                    require_no_crystals: true,
                    ..Default::default()
                },
                effects: vec![Effect::GainCrystals(n)],
            });
            return Some(2);
        }
    }

    // "Tap: Look at the top card of your deck; you may put it on the bottom. If you have N or more Crystal, gain M life."
    if s1 == "Tap: Look at the top card of your deck; you may put it on the bottom" {
        if let Some(rest) = s2.strip_prefix("If you have ") {
            if let Some((n_s, after)) = rest.split_once(" or more Crystal, gain ") {
                if let Some(m_s) = after.strip_suffix(" life") {
                    if let (Ok(n), Ok(m)) = (n_s.parse::<u32>(), m_s.parse::<u32>()) {
                        out.activated.push(ActivatedAbility {
                            cost: ActivatedCost {
                                tap: true,
                                ..Default::default()
                            },
                            effects: vec![
                                Effect::Scry {
                                    count: 1,
                                    to_hand: 0,
                                    keep_on_top: false,
                                },
                                Effect::Conditional {
                                    condition: Condition::ControlsCrystalsAtLeast(n),
                                    then_effects: vec![Effect::GainLife(m)],
                                    else_effects: vec![],
                                },
                            ],
                        });
                        return Some(2);
                    }
                }
            }
        }
    }

    // "When <SELF> enters play, Store N. You gain M life."
    if let Some(n) = s1
        .strip_prefix("When <SELF> enters play, Store ")
        .and_then(|x| x.parse::<u32>().ok())
    {
        if let Some(m) =
            strip_prefix_suffix(s2, "You gain ", " life").and_then(|x| x.parse::<u32>().ok())
        {
            out.triggers.push(TriggeredAbility {
                event: TriggerEvent::EntersPlay,
                condition: Condition::Always,
                effects: vec![Effect::GainCrystals(n), Effect::GainLife(m)],
            });
            return Some(2);
        }
    }

    // "Ready target soldier you control. It gets +A/+H until end of turn."
    if s1 == "Ready target soldier you control" {
        if let Some(stat_str) = strip_prefix_suffix(s2, "It gets ", " until end of turn") {
            if let Some((a, h)) = parse_stat_pair(stat_str) {
                out.spell_effects.push(Effect::ReadyTarget {
                    target: TargetSpec::FriendlySoldier,
                });
                out.spell_effects.push(Effect::BuffTarget {
                    target: TargetSpec::FriendlySoldier,
                    atk: a,
                    hp: h,
                    keyword: None,
                    alt_if_subtype: None,
                });
                return Some(2);
            }
        }
    }

    None
}

fn parse_single_sentence(s: &str, card_type: CardType, out: &mut CardAbilities) -> bool {
    // 1. Enters play tapped rules
    if s == "<SELF> enters play tapped" || s == "Enters play tapped" {
        out.enters_tapped = EntersTappedRule::AlwaysTapped;
        return true;
    }
    if s == "<SELF> enters play tapped unless you control two or more basic Lands" {
        out.enters_tapped = EntersTappedRule::TappedUnlessBasicLands(2);
        return true;
    }
    if s == "<SELF> enters play tapped unless you control a basic Land" {
        out.enters_tapped = EntersTappedRule::TappedUnlessBasicLands(1);
        return true;
    }
    if s == "<SELF> enters play tapped unless you control another Land" {
        out.enters_tapped = EntersTappedRule::TappedUnlessAnotherLand;
        return true;
    }

    // 2. Mend N
    if let Some(n) = s.strip_prefix("Mend ").and_then(|x| x.parse::<u32>().ok()) {
        out.mend = Some(n);
        return true;
    }

    // 3. Replacement effects (Twilight)
    if s == "The first time <SELF> would be destroyed in a match, tap it and remove all damage from it instead" {
        out.replacements.push(ReplacementEffect::SurviveFirstDestruction);
        return true;
    }

    // 4. Activated abilities (contain ": " before an effect, starting with Tap / Pay / Break)
    if let Some(act) = try_parse_activated(s) {
        out.activated.push(act);
        return true;
    }

    // 5. Triggered abilities
    if let Some(trig) = try_parse_triggered(s) {
        out.triggers.push(trig);
        return true;
    }

    // 6. Static modifiers (Bearer, While, Other, During Night, Your Equip costs, etc.)
    if let Some(mods) = try_parse_static(s) {
        out.static_mods.extend(mods);
        return true;
    }

    // 7. Spell one-shot effects (including Choose one)
    if card_type == CardType::Spell {
        if let Some(effs) = parse_effect_list(s) {
            out.spell_effects.extend(effs);
            return true;
        }
    }

    false
}

fn try_parse_activated(s: &str) -> Option<ActivatedAbility> {
    let (cost_part, effect_part) = s.split_once(": ")?;
    // Make sure this isn't "Choose one: ..."
    if cost_part == "Choose one" {
        return None;
    }

    let cost = parse_activated_cost(cost_part)?;
    let effects = parse_effect_list(effect_part)?;
    Some(ActivatedAbility { cost, effects })
}

fn parse_activated_cost(c: &str) -> Option<ActivatedCost> {
    let mut cost = ActivatedCost::default();
    match c {
        "Tap" | "Tap <SELF>" => {
            cost.tap = true;
            return Some(cost);
        }
        "Tap and break <SELF>" => {
            cost.tap = true;
            cost.break_self = true;
            return Some(cost);
        }
        "Break <SELF>" => {
            cost.break_self = true;
            return Some(cost);
        }
        _ => {}
    }

    if let Some(n) = strip_prefix_suffix(c, "Pay ", " and tap")
        .or_else(|| strip_prefix_suffix(c, "Pay ", " and tap <SELF>"))
        .and_then(|x| x.parse::<u32>().ok())
    {
        cost.generic_essence = n;
        cost.tap = true;
        return Some(cost);
    }

    if let Some(n) = strip_prefix_suffix(c, "Pay ", ", tap, and break <SELF>")
        .and_then(|x| x.parse::<u32>().ok())
    {
        cost.generic_essence = n;
        cost.tap = true;
        cost.break_self = true;
        return Some(cost);
    }

    if let Some(n) =
        strip_prefix_suffix(c, "Pay ", " and break <SELF>").and_then(|x| x.parse::<u32>().ok())
    {
        cost.generic_essence = n;
        cost.break_self = true;
        return Some(cost);
    }

    None
}

fn try_parse_triggered(s: &str) -> Option<TriggeredAbility> {
    // Enters play
    if let Some(rest) = s.strip_prefix("When <SELF> enters play, ") {
        let effects = parse_effect_list(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::EntersPlay,
            condition: Condition::Always,
            effects,
        });
    }

    // Destroyed
    if let Some(rest) = s
        .strip_prefix("When <SELF> is destroyed, ")
        .or_else(|| s.strip_prefix("When it is destroyed, "))
    {
        let effects = parse_effect_list(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::Destroyed,
            condition: Condition::Always,
            effects,
        });
    }

    // Other friendly soldier destroyed
    if let Some(rest) =
        s.strip_prefix("Once per turn, whenever another soldier you control is destroyed, ")
    {
        if let Some(inner) = rest.strip_prefix("you may pay ") {
            if let Some((n_str, sub_rest)) = inner.split_once(" to return a ") {
                if let Some(sub) = sub_rest.strip_suffix(" from your discard pile to your hand") {
                    if let Ok(n) = n_str.parse::<u32>() {
                        return Some(TriggeredAbility {
                            event: TriggerEvent::OtherFriendlyDestroyed {
                                once_per_turn: true,
                            },
                            condition: Condition::Always,
                            effects: vec![Effect::PayToReturnFromDiscard {
                                cost: n,
                                subtype: sub.to_string(),
                            }],
                        });
                    }
                }
            }
        }
        let effects = parse_effect_list(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::OtherFriendlyDestroyed {
                once_per_turn: true,
            },
            condition: Condition::Always,
            effects,
        });
    }
    if let Some(rest) = s.strip_prefix("Whenever another soldier you control is destroyed, ") {
        let effects = parse_effect_list(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::OtherFriendlyDestroyed {
                once_per_turn: false,
            },
            condition: Condition::Always,
            effects,
        });
    }

    // Start of turn
    if let Some(rest) = s.strip_prefix("At the start of your turn, ") {
        if let Some(inner) = rest.strip_prefix("if ") {
            let (cond_str, eff_str) = inner.split_once(", ")?;
            let condition = parse_condition(cond_str)?;
            let effects = parse_effect_list(eff_str)?;
            return Some(TriggeredAbility {
                event: TriggerEvent::StartOfTurn,
                condition,
                effects,
            });
        }
        let effects = parse_effect_list(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::StartOfTurn,
            condition: Condition::Always,
            effects,
        });
    }

    // Blocks
    if s == "Whenever <SELF> blocks a soldier, that soldier doesn't become Ready during its controller's next Ready phase" {
        return Some(TriggeredAbility {
            event: TriggerEvent::SelfBlocks,
            condition: Condition::Always,
            effects: vec![Effect::FreezeTarget(TargetSpec::TriggeringSoldier)],
        });
    }

    // Bearer blocks or becomes blocked
    if let Some(rest) = s.strip_prefix("Whenever the bearer blocks or becomes blocked, deal ") {
        if let Some(n) = rest
            .strip_suffix(
                " damage to one enemy soldier fighting it, chosen by the bearer's controller",
            )
            .and_then(|x| x.parse::<u32>().ok())
        {
            return Some(TriggeredAbility {
                event: TriggerEvent::BearerBlocksOrBlocked {
                    hit_all_fighting: false,
                },
                condition: Condition::Always,
                effects: vec![Effect::DealDamage {
                    amount: ValueExpr::Fixed(n),
                    target: TargetSpec::TriggeringSoldier,
                    if_shadow_instead: None,
                    also_damage_controller: 0,
                }],
            });
        }
        if let Some(n) = rest
            .strip_suffix(" damage to each enemy soldier fighting it")
            .and_then(|x| x.parse::<u32>().ok())
        {
            return Some(TriggeredAbility {
                event: TriggerEvent::BearerBlocksOrBlocked {
                    hit_all_fighting: true,
                },
                condition: Condition::Always,
                effects: vec![Effect::DealDamage {
                    amount: ValueExpr::Fixed(n),
                    target: TargetSpec::TriggeringSoldier,
                    if_shadow_instead: None,
                    also_damage_controller: 0,
                }],
            });
        }
    }

    // Attacks
    if let Some(rest) = s.strip_prefix("Whenever <SELF> attacks, ") {
        let effects = parse_effect_list(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::SelfAttacks,
            condition: Condition::Always,
            effects,
        });
    }
    if let Some(rest) = s.strip_prefix("Whenever <SELF> attacks alongside another soldier, ") {
        let (a, h) = parse_self_temp_buff(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::SelfAttacksWithAnother,
            condition: Condition::Always,
            effects: vec![Effect::BuffTarget {
                target: TargetSpec::TriggeringSoldier,
                atk: a,
                hp: h,
                keyword: None,
                alt_if_subtype: None,
            }],
        });
    }
    if let Some(rest) = s.strip_prefix("Whenever a soldier you control attacks alone, ") {
        let (a, h) = parse_self_temp_buff(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::FriendlyAttacksAlone,
            condition: Condition::Always,
            effects: vec![Effect::BuffTarget {
                target: TargetSpec::TriggeringSoldier,
                atk: a,
                hp: h,
                keyword: None,
                alt_if_subtype: None,
            }],
        });
    }
    if let Some(rest) = s.strip_prefix("Whenever a soldier you control attacks, if ") {
        let (cond_str, eff_str) = rest.split_once(", ")?;
        let condition = parse_condition(cond_str)?;
        let (a, h) = parse_self_temp_buff(eff_str)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::FriendlyAttacks,
            condition,
            effects: vec![Effect::BuffTarget {
                target: TargetSpec::TriggeringSoldier,
                atk: a,
                hp: h,
                keyword: None,
                alt_if_subtype: None,
            }],
        });
    }

    // Deals combat damage to player
    if s == "Whenever <SELF> deals combat damage to a player with more life or more cards in hand than you, draw a card" {
        return Some(TriggeredAbility {
            event: TriggerEvent::DealsCombatDamageToPlayer,
            condition: Condition::OpponentMoreLifeOrHand,
            effects: vec![Effect::DrawCards(1)],
        });
    }
    if s == "Whenever <SELF> deals combat damage to a player with more life than you, draw a card" {
        return Some(TriggeredAbility {
            event: TriggerEvent::DealsCombatDamageToPlayer,
            condition: Condition::OpponentMoreLife,
            effects: vec![Effect::DrawCards(1)],
        });
    }

    // Faction soldier enters play
    if let Some(rest) = s.strip_prefix("Whenever a ") {
        if let Some((fac_str, after)) = rest.split_once(" soldier you control enters play, ") {
            if let Some(fac) = Faction::parse_single(fac_str) {
                let effects = parse_effect_list(after)?;
                return Some(TriggeredAbility {
                    event: TriggerEvent::FriendlyFactionSoldierEnters(fac),
                    condition: Condition::Always,
                    effects,
                });
            }
        }
    }

    // Play an Amplified Spell
    if let Some(rest) = s.strip_prefix("Whenever you play an Amplified Spell, ") {
        if let Some((a, h)) = parse_self_temp_buff(rest) {
            return Some(TriggeredAbility {
                event: TriggerEvent::PlayAmplifiedSpell,
                condition: Condition::Always,
                effects: vec![Effect::BuffTarget {
                    target: TargetSpec::TriggeringSoldier,
                    atk: a,
                    hp: h,
                    keyword: None,
                    alt_if_subtype: None,
                }],
            });
        }
        let effects = parse_effect_list(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::PlayAmplifiedSpell,
            condition: Condition::Always,
            effects,
        });
    }

    // Store Crystal trigger
    if let Some(n) = strip_prefix_suffix(
        s,
        "Once during each of your turns, when you Store Crystal, Store ",
        " additional Crystal",
    )
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(TriggeredAbility {
            event: TriggerEvent::StoreCrystal {
                once_per_turn: true,
            },
            condition: Condition::Always,
            effects: vec![Effect::GainCrystals(n)],
        });
    }

    // Faerie enters play triggers
    if let Some(rest) = s.strip_prefix("Whenever another Faerie you control enters play, ") {
        let effects = parse_effect_list(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::FriendlySubtypeEnters {
                subtype: "Faerie".into(),
                exclude_self: true,
            },
            condition: Condition::Always,
            effects,
        });
    }
    if let Some(rest) = s.strip_prefix("Whenever a Faerie you control enters play, ") {
        let effects = parse_effect_list(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::FriendlySubtypeEnters {
                subtype: "Faerie".into(),
                exclude_self: false,
            },
            condition: Condition::Always,
            effects,
        });
    }

    // Bearer deals combat damage to player
    if let Some(rest) = s.strip_prefix("Whenever the bearer deals combat damage to a player, ") {
        let effects = parse_effect_list(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::BearerDealsCombatDamageToPlayer,
            condition: Condition::Always,
            effects,
        });
    }

    // Play a Relic
    if let Some(rest) = s.strip_prefix("Once per turn, when you play a Relic, ") {
        let effects = parse_effect_list(rest)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::PlayRelic {
                once_per_turn: true,
            },
            condition: Condition::Always,
            effects,
        });
    }

    // Equip Gear
    if let Some(rest) = s.strip_prefix("Whenever you Equip Gear, the bearer gets ") {
        let stat_str = rest.strip_suffix(" until end of turn")?;
        let (a, h) = parse_stat_delta(stat_str)?;
        return Some(TriggeredAbility {
            event: TriggerEvent::EquipGear,
            condition: Condition::Always,
            effects: vec![Effect::BuffTarget {
                target: TargetSpec::TriggeringSoldier,
                atk: a,
                hp: h,
                keyword: None,
                alt_if_subtype: None,
            }],
        });
    }

    None
}

fn parse_self_temp_buff(s: &str) -> Option<(i32, i32)> {
    let rest = s
        .strip_prefix("it gets ")
        .or_else(|| s.strip_prefix("<SELF> gets "))?;
    let stat_str = rest.strip_suffix(" until end of turn")?;
    parse_stat_delta(stat_str)
}

fn try_parse_static(s: &str) -> Option<Vec<StaticModifier>> {
    // Vanguard while blocking
    if s == "<SELF> have Vanguard while blocking" || s == "<SELF> has Vanguard while blocking" {
        return Some(vec![StaticModifier::VanguardWhileBlocking]);
    }

    // Crystal cap & Amplified spell discount
    if let Some(rest) = s.strip_prefix("You can have up to ") {
        if let Some((n_s, _)) = rest.split_once(" Crystal instead of ") {
            if let Ok(n) = n_s.parse::<u32>() {
                return Some(vec![StaticModifier::MaxCrystalCap(n)]);
            }
        }
    }
    if let Some(n) = strip_prefix_suffix(
        s,
        "Amplified Spells you play cost ",
        " less generic Essence",
    )
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![StaticModifier::AmplifiedSpellDiscount(n)]);
    }
    if let Some(rest) =
        s.strip_prefix("Whenever it is Night during your turn, Faeries you control get ")
    {
        let (atk, hp) = parse_stat_delta(rest)?;
        return Some(vec![StaticModifier::NightFriendlySubtypeBoost {
            subtype: "Faerie".into(),
            atk,
            hp,
        }]);
    }
    if let Some(kw_str) = s.strip_prefix("Other Faeries you control have ") {
        let kw = Keyword::parse(kw_str)?;
        return Some(vec![StaticModifier::OtherFriendlyKeyword {
            filter: SoldierFilter::OtherFriendlySubtypes(vec!["Faerie".into()]),
            keyword: kw,
        }]);
    }

    // Equip cost reduction
    if let Some(rest) = s.strip_prefix("Your Equip costs are reduced by ") {
        if let Some((amt_s, min_s)) = rest.split_once(", to a minimum of ") {
            if let (Ok(amount), Ok(min_cost)) = (amt_s.parse::<u32>(), min_s.parse::<u32>()) {
                return Some(vec![StaticModifier::EquipCostReduction {
                    amount,
                    min_cost,
                }]);
            }
        }
    }

    // Damage reductions
    if let Some(n) = s
        .strip_prefix("Reduce damage dealt to the bearer by Shadow soldiers and Shadow spells by ")
        .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![StaticModifier::BearerShadowDamageReduction(n)]);
    }
    if let Some(n) = s
        .strip_prefix("Reduce damage dealt to <SELF> by non-combat sources by ")
        .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![StaticModifier::SelfNonCombatDamageReduction(n)]);
    }

    // Enemy enters tapped while controlling Lands of Ice
    if let Some(rest) = s.strip_prefix("Enemy soldiers entering play while you control a ") {
        if let Some((land, after)) = rest.split_once(" enter tapped if their cost is ") {
            if let Some(n) = after
                .strip_suffix(" or less")
                .and_then(|x| x.parse::<u32>().ok())
            {
                return Some(vec![StaticModifier::EnemyEntersTappedIfCostAtMost {
                    max_cost: n,
                    require_land: land.to_string(),
                }]);
            }
        }
    }

    // Bearer static modifiers
    if let Some(rest) = s.strip_prefix("Bearer gets ") {
        let (atk, hp, kw) = parse_stat_and_keyword(rest)?;
        return Some(vec![StaticModifier::BearerStatBoost {
            condition: Condition::Always,
            atk,
            hp,
            keyword: kw,
        }]);
    }
    if let Some(rest) = s.strip_prefix("If the bearer is a ") {
        let (sub, after) = rest.split_once(", it also gets ")?;
        let (atk, hp, kw) = parse_stat_and_keyword(after)?;
        return Some(vec![StaticModifier::BearerStatBoost {
            condition: Condition::BearerIsSubtype(sub.to_string()),
            atk,
            hp,
            keyword: kw,
        }]);
    }

    // During Night
    if let Some(rest) = s.strip_prefix("During Night, ") {
        if let Some(after) = rest.strip_prefix("your Shadow soldiers get ") {
            let (atk, hp) = parse_stat_delta(after)?;
            return Some(vec![StaticModifier::OtherFriendlyStatBoost {
                filter: SoldierFilter::FriendlyFaction(Faction::Shadow),
                atk,
                hp,
            }]);
        }
        if let Some(after) = rest
            .strip_prefix("<SELF> transforms and gets ")
            .or_else(|| rest.strip_prefix("<SELF> gets "))
        {
            let (atk, hp) = parse_stat_delta(after)?;
            return Some(vec![StaticModifier::SelfStatBoost {
                condition: Condition::IsNight,
                atk,
                hp,
                keyword: None,
            }]);
        }
    }

    // While <cond>, <SELF> gets ... / has ...
    if let Some(rest) = s.strip_prefix("While ") {
        let (cond_str, eff_str) = rest.split_once(", ")?;
        let condition = parse_condition(cond_str)?;
        if let Some(kw_str) = eff_str.strip_prefix("<SELF> has ") {
            let kw = Keyword::parse(kw_str)?;
            return Some(vec![StaticModifier::SelfStatBoost {
                condition,
                atk: 0,
                hp: 0,
                keyword: Some(kw),
            }]);
        }
        let stat_part = eff_str
            .strip_prefix("<SELF> gets ")
            .or_else(|| eff_str.strip_prefix("it gets "))
            .or_else(|| eff_str.strip_prefix("he gets "))
            .or_else(|| eff_str.strip_prefix("she gets "))?;
        let (atk, hp, kw) = parse_stat_and_keyword(stat_part)?;
        return Some(vec![StaticModifier::SelfStatBoost {
            condition,
            atk,
            hp,
            keyword: kw,
        }]);
    }

    // "<SELF> get +N Attack while <cond>"
    if let Some(rest) = s.strip_prefix("<SELF> get ") {
        let (stat_part, cond_str) = rest.split_once(" while ")?;
        let condition = parse_condition(cond_str)?;
        let (atk, hp) = parse_stat_delta(stat_part)?;
        return Some(vec![StaticModifier::SelfStatBoost {
            condition,
            atk,
            hp,
            keyword: None,
        }]);
    }

    // "Other <group> you control get +A/+H"
    if let Some(rest) = s.strip_prefix("Other ") {
        let (group_str, stat_str) = rest.split_once(" you control get ")?;
        let (atk, hp, kw) = parse_stat_and_keyword(stat_str)?;
        let filter = match group_str {
            "soldiers" => SoldierFilter::OtherFriendly,
            "Shadow soldiers" => SoldierFilter::OtherFriendlyFaction(Faction::Shadow),
            "Trolls" => SoldierFilter::OtherFriendlySubtypes(vec!["Troll".into()]),
            "Goblins" => SoldierFilter::OtherFriendlySubtypes(vec!["Goblin".into()]),
            "Knights" => SoldierFilter::OtherFriendlySubtypes(vec!["Knight".into()]),
            "Elves" => SoldierFilter::OtherFriendlySubtypes(vec!["Elf".into()]),
            "Undead" => SoldierFilter::OtherFriendlySubtypes(vec!["Undead".into()]),
            "Knights and Foot Soldiers" => {
                SoldierFilter::OtherFriendlySubtypes(vec!["Knight".into(), "Foot Soldier".into()])
            }
            "Elves and Halflings" => {
                SoldierFilter::OtherFriendlySubtypes(vec!["Elf".into(), "Halfling".into()])
            }
            "Faeries" => SoldierFilter::OtherFriendlySubtypes(vec!["Faerie".into()]),
            _ => return None,
        };
        let mut mods = vec![StaticModifier::OtherFriendlyStatBoost {
            filter: filter.clone(),
            atk,
            hp,
        }];
        if let Some(keyword) = kw {
            mods.push(StaticModifier::OtherFriendlyKeyword { filter, keyword });
        }
        return Some(mods);
    }

    None
}

fn parse_condition(c: &str) -> Option<Condition> {
    if c == "you have Crystal" {
        return Some(Condition::ControlsCrystalsAtLeast(1));
    }
    if let Some(n) =
        strip_prefix_suffix(c, "you have ", " Crystal").and_then(|x| x.parse::<u32>().ok())
    {
        return Some(Condition::ControlsCrystalsAtLeast(n));
    }
    if c == "<SELF> is attacking" {
        return Some(Condition::IsAttacking);
    }
    if c == "<SELF> is blocking" {
        return Some(Condition::IsBlocking);
    }
    if c == "<SELF> bears any Gear" {
        return Some(Condition::BearsAnyGear);
    }
    if let Some(gear_name) = c.strip_prefix("<SELF> bears ") {
        return Some(Condition::BearsNamedGear(gear_name.to_string()));
    }
    if let Some(n) =
        strip_prefix_suffix(c, "you control ", " or more Lands").and_then(|x| x.parse::<u32>().ok())
    {
        return Some(Condition::ControlsLandsAtLeast(n));
    }
    if let Some(n) = strip_prefix_suffix(c, "you control ", " or more soldiers")
        .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(Condition::ControlsSoldiersAtLeast(n));
    }
    if let Some(n) = strip_prefix_suffix(c, "you control ", " or more Relics")
        .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(Condition::ControlsRelicsAtLeast(n));
    }
    if let Some(sub) = c.strip_prefix("you control another ") {
        return Some(Condition::ControlsOtherSubtype(sub.to_string()));
    }
    if let Some(name) = c.strip_prefix("you control a ") {
        if matches!(
            name,
            "Forest" | "Lands of Ice" | "Shadow Lands" | "Sand Dunes" | "Green Plains"
        ) {
            return Some(Condition::ControlsLandNamed(name.to_string()));
        }
        return Some(Condition::ControlsSubtype(name.to_string()));
    }
    None
}

/// Parse one or more effects joined by simple connectors (or "Choose one:").
fn parse_effect_list(s: &str) -> Option<Vec<Effect>> {
    let s = s.trim();

    // "Choose one: A, or B"
    if let Some(rest) = s.strip_prefix("Choose one: ") {
        let (a, b) = rest.split_once(", or ")?;
        let opt_a = parse_effect_list(a)?;
        let opt_b = parse_effect_list(b)?;
        return Some(vec![Effect::ChooseOne {
            options: vec![opt_a, opt_b],
        }]);
    }

    // Amplified: ...
    if let Some(rest) = s.strip_prefix("Amplified: ") {
        if let Some(n) = rest
            .strip_prefix("deal ")
            .and_then(|r| r.split_once(" damage instead of "))
            .and_then(|(a, _)| a.parse::<u32>().ok())
        {
            return Some(vec![Effect::AmplifiedDamageOverride(n)]);
        }
        if rest == "draw an additional card" {
            return Some(vec![Effect::Amplified(Box::new(Effect::DrawCards(1)))]);
        }
        if rest == "those soldiers don't become Ready during their controllers' next Ready phase" {
            return Some(vec![Effect::Amplified(Box::new(Effect::FreezeTarget(
                TargetSpec::TriggeringSoldier,
            )))]);
        }
        if let Some(kw_str) =
            strip_prefix_suffix(rest, "those soldiers also gain ", " until end of turn")
        {
            let kw = Keyword::parse(kw_str)?;
            return Some(vec![Effect::Amplified(Box::new(Effect::BuffAll {
                filter: SoldierFilter::AllFriendly,
                atk: 0,
                hp: 0,
                keyword: Some(kw),
            }))]);
        }
        if let Some(stat_str) =
            strip_prefix_suffix(rest, "that soldier also gets ", " until end of turn")
        {
            let (atk, hp) = parse_stat_delta(stat_str)?;
            return Some(vec![Effect::Amplified(Box::new(Effect::BuffTarget {
                target: TargetSpec::TriggeringSoldier,
                atk,
                hp,
                keyword: None,
                alt_if_subtype: None,
            }))]);
        }
        if rest == "prevent all damage that would be dealt to you this turn" {
            return Some(vec![Effect::Amplified(Box::new(
                Effect::PreventAllDamageToPlayerThisTurn,
            ))]);
        }
        let sub = parse_effect_list(rest)?;
        let eff = if sub.len() == 1 {
            sub.into_iter().next().unwrap()
        } else {
            return None;
        };
        return Some(vec![Effect::Amplified(Box::new(eff))]);
    }

    // Store N, then <effect> / Store N and gain M life
    if let Some(rest) = s.strip_prefix("Store ") {
        if let Some((n_s, after)) = rest
            .split_once(", then ")
            .or_else(|| rest.split_once(" and "))
        {
            if let Ok(n) = n_s.parse::<u32>() {
                let mut effs = vec![Effect::GainCrystals(n)];
                effs.extend(parse_effect_list(after)?);
                return Some(effs);
            }
        }
    }

    // Essence-producing abilities (starts with "Add ")
    if s.starts_with("Add ") {
        if let Some(opts) = parse_essence_options(s) {
            return Some(vec![Effect::AddEssence(opts)]);
        }
    }

    // Compound: "gain N life and another target soldier gets +A/+H until end of turn"
    if let Some(rest) = s.strip_prefix("gain ") {
        if let Some((n_str, after)) = rest.split_once(" life and ") {
            if let Ok(n) = n_str.parse::<u32>() {
                let mut effs = vec![Effect::GainLife(n)];
                effs.extend(parse_effect_list(after)?);
                return Some(effs);
            }
        }
    }

    // Compound: "Destroy target soldier without Skyborne and gain N life"
    if let Some(n) = s
        .strip_prefix("Destroy target soldier without Skyborne and gain ")
        .and_then(|x| x.strip_suffix(" life"))
        .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![
            Effect::Destroy {
                target: TargetSpec::SoldierWithoutSkyborne,
            },
            Effect::GainLife(n),
        ]);
    }

    // Compound: "Deal N damage to target soldier and N2 damage to another target Shadow soldier"
    if let Some(rest) = s.strip_prefix("Deal ") {
        if let Some((n1_s, after)) = rest.split_once(" damage to target soldier and ") {
            if let Some(n2_s) = after.strip_suffix(" damage to another target Shadow soldier") {
                if let (Ok(n1), Ok(n2)) = (n1_s.parse::<u32>(), n2_s.parse::<u32>()) {
                    return Some(vec![Effect::DealDamageToTargetAndShadow {
                        primary: n1,
                        secondary_shadow: n2,
                    }]);
                }
            }
        }
    }

    if s == "Draw 2 cards if you control a Faerie; otherwise draw 1 card and gain 2 life" {
        return Some(vec![Effect::Conditional {
            condition: Condition::ControlsSubtype("Faerie".into()),
            then_effects: vec![Effect::DrawCards(2)],
            else_effects: vec![Effect::DrawCards(1), Effect::GainLife(2)],
        }]);
    }

    // Compound: "Deal N damage to ... and [you ]gain M life"
    if let Some((left, right)) = s
        .split_once(" and you gain ")
        .or_else(|| s.split_once(" and gain "))
    {
        if left.starts_with("Deal ") || left.starts_with("deal ") || left.starts_with("Draw ") {
            if let Some(m) = right
                .strip_suffix(" life")
                .and_then(|x| x.parse::<u32>().ok())
            {
                let mut effs = parse_single_effect(left)?;
                effs.push(Effect::GainLife(m));
                return Some(effs);
            }
        }
    }

    // Compound: "Target opponent loses N life and you gain M life"
    if let Some(rest) = s.strip_prefix("Target opponent loses ") {
        if let Some((n_s, m_rest)) = rest.split_once(" life and you gain ") {
            if let Some(m_s) = m_rest.strip_suffix(" life") {
                if let (Ok(n), Ok(m)) = (n_s.parse::<u32>(), m_s.parse::<u32>()) {
                    return Some(vec![Effect::OpponentLoseLife(n), Effect::GainLife(m)]);
                }
            }
        }
    }

    // Compound: "Target opponent discards N card(s) and loses M life"
    if let Some(rest) = s.strip_prefix("Target opponent discards ") {
        if let Some((n_s, m_rest)) = rest
            .split_once(" card(s) and loses ")
            .or_else(|| rest.split_once(" cards and loses "))
            .or_else(|| rest.split_once(" card and loses "))
        {
            if let Some(m_s) = m_rest.strip_suffix(" life") {
                if let (Ok(n), Ok(m)) = (n_s.parse::<u32>(), m_s.parse::<u32>()) {
                    return Some(vec![
                        Effect::DiscardCards {
                            target_opponent: true,
                            count: n,
                        },
                        Effect::OpponentLoseLife(m),
                    ]);
                }
            }
        }
    }

    // Compound: "Draw N card(s) and lose M life"
    if let Some((left, right)) = s.split_once(" and lose ") {
        if let Some(m) = right
            .strip_suffix(" life")
            .and_then(|x| x.parse::<u32>().ok())
        {
            let mut effs = parse_single_effect(left)?;
            effs.push(Effect::LoseLife(m));
            return Some(effs);
        }
    }

    // Compound: "draw a card, then discard a card" / "Draw N card(s), then discard a card"
    if let Some((left, right)) = s.split_once(", then discard a card") {
        if right.is_empty() {
            let mut effs = parse_single_effect(left)?;
            effs.push(Effect::DiscardCards {
                target_opponent: false,
                count: 1,
            });
            return Some(effs);
        }
    }

    parse_single_effect(s)
}

fn parse_single_effect(s: &str) -> Option<Vec<Effect>> {
    // Normalize leading lowercase for triggered clauses
    let lower_first = s.to_string();

    // Gain life
    if let Some(n) = s
        .strip_prefix("You gain ")
        .or_else(|| s.strip_prefix("Gain "))
        .or_else(|| s.strip_prefix("gain "))
        .and_then(|x| x.strip_suffix(" life"))
        .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::GainLife(n)]);
    }

    // Opponent loses life
    if let Some(n) = s
        .strip_prefix("each opponent loses ")
        .or_else(|| s.strip_prefix("Each opponent loses "))
        .and_then(|x| x.strip_suffix(" life"))
        .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::EachOpponentLoseLife(n)]);
    }

    // Store N (GainCrystals)
    if let Some(n) = s.strip_prefix("Store ").and_then(|x| x.parse::<u32>().ok()) {
        return Some(vec![Effect::GainCrystals(n)]);
    }

    // Conditional Store on Shadow
    if let Some(rest) = s.strip_prefix("If it is a Shadow soldier, Store ") {
        if let Some((a_s, b_s)) = rest.split_once("; otherwise Store ") {
            if let (Ok(a), Ok(b)) = (a_s.parse::<u32>(), b_s.parse::<u32>()) {
                return Some(vec![Effect::StoreConditionalOnShadow {
                    if_shadow: a,
                    otherwise: b,
                }]);
            }
        }
    }

    // Conditional Faerie checks on spells
    if s == "If Faerie Love Spell is in your discard pile, draw a card" {
        return Some(vec![Effect::Conditional {
            condition: Condition::CardInDiscard("Faerie Love Spell".into()),
            then_effects: vec![Effect::DrawCards(1)],
            else_effects: vec![],
        }]);
    }
    if let Some(n) = strip_prefix_suffix(s, "If it is a Faerie, gain ", " life")
        .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::IfTargetSubtypeGainLife {
            subtype: "Faerie".into(),
            life: n,
        }]);
    }
    if s == "Draw 2 cards if you control a Faerie; otherwise draw 1 card and gain 2 life" {
        return Some(vec![Effect::Conditional {
            condition: Condition::ControlsSubtype("Faerie".into()),
            then_effects: vec![Effect::DrawCards(2)],
            else_effects: vec![Effect::DrawCards(1), Effect::GainLife(2)],
        }]);
    }

    // Search for Faerie Love Spell or another Faerie card
    if s == "search your deck for Faerie Love Spell or another Faerie card, reveal it, put it into your hand, then shuffle" {
        return Some(vec![Effect::SearchNamedOrSubtype {
            card_name: "Faerie Love Spell".into(),
            subtype: "Faerie".into(),
        }]);
    }

    // Return Faerie Love Spell from discard
    if s == "you may return Faerie Love Spell from your discard pile to your hand"
        || s == "you may return a Faerie Love Spell from your discard pile to your hand"
    {
        return Some(vec![Effect::ReturnNamedFromDiscard {
            card_name: "Faerie Love Spell".into(),
            bonus_life: 0,
            fallback: vec![],
        }]);
    }

    // Ready target Land you control
    if s == "ready target Land you control" {
        return Some(vec![Effect::ReadyTarget {
            target: TargetSpec::FriendlyLand,
        }]);
    }

    // Can't attack / block variants
    if s == "Target enemy soldier can't attack or block until end of turn" {
        return Some(vec![Effect::PreventAttackOrBlock {
            target: TargetSpec::EnemySoldier,
        }]);
    }
    if s == "target enemy soldier can't attack until the end of your next turn" {
        return Some(vec![Effect::PreventAttackUntilEndOfTurn {
            target: TargetSpec::EnemySoldier,
        }]);
    }
    if let Some(n) = strip_prefix_suffix(
        s,
        "Target enemy soldier with Attack ",
        " or less can't attack until end of turn",
    )
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::PreventAttackUntilEndOfTurn {
            target: TargetSpec::EnemySoldierMaxAttack(n),
        }]);
    }
    if s == "Target enemy soldier can't block this turn" {
        return Some(vec![Effect::PreventBlockThisTurn {
            target: TargetSpec::EnemySoldier,
        }]);
    }

    // Return up to three target enemy soldiers to their owners' hands
    if s == "Return up to three target enemy soldiers to their owners' hands" {
        return Some(vec![Effect::ReturnToHand {
            target: TargetSpec::UpToEnemySoldiers(3),
        }]);
    }

    // Scry semicolon variant
    if let Some(n) = strip_prefix_suffix(
        s,
        "Look at the top ",
        " cards of your deck; put one into your hand and the rest on the bottom in any order",
    )
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::Scry {
            count: n,
            to_hand: 1,
            keep_on_top: false,
        }]);
    }

    // Night
    if s == "It becomes Night until the end of this turn" {
        return Some(vec![Effect::SetNightUntilEndOfTurn]);
    }

    // Draw cards
    if s == "Draw a card" || s == "draw a card" {
        return Some(vec![Effect::DrawCards(1)]);
    }
    if let Some(n) = s
        .strip_prefix("Draw ")
        .or_else(|| s.strip_prefix("draw "))
        .and_then(|x| {
            x.strip_suffix(" card(s)")
                .or_else(|| x.strip_suffix(" cards"))
                .or_else(|| x.strip_suffix(" card"))
        })
        .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::DrawCards(n)]);
    }

    // Scry / Look at top
    if s == "look at the top card of your deck; you may put it on the bottom" {
        return Some(vec![Effect::Scry {
            count: 1,
            to_hand: 0,
            keep_on_top: false,
        }]);
    }
    if let Some(n) = strip_prefix_suffix(
        s,
        "Look at the top ",
        " cards of your deck, then return them to the top in any order",
    )
    .or_else(|| {
        strip_prefix_suffix(
            s,
            "look at the top ",
            " cards of your deck, then return them to the top in any order",
        )
    })
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::Scry {
            count: n,
            to_hand: 0,
            keep_on_top: true,
        }]);
    }
    if let Some(n) = strip_prefix_suffix(
        s,
        "look at the top ",
        " cards of your deck; put one in your hand and the other on the bottom",
    )
    .or_else(|| {
        strip_prefix_suffix(
            s,
            "Look at the top ",
            " cards of your deck, put one into your hand, and put the rest on the bottom",
        )
    })
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::Scry {
            count: n,
            to_hand: 1,
            keep_on_top: false,
        }]);
    }

    // Search basic Land
    if s == "Search your deck for a basic Land, put it into play tapped, then shuffle" {
        return Some(vec![Effect::SearchBasicLand {
            count: 1,
            to_play_tapped: true,
        }]);
    }
    if s == "Search your deck for a basic Land, put it into your hand, then shuffle"
        || s == "search your deck for a basic Land, put it into your hand, then shuffle"
    {
        return Some(vec![Effect::SearchBasicLand {
            count: 1,
            to_play_tapped: false,
        }]);
    }
    if let Some(n) = strip_prefix_suffix(
        s,
        "Search your deck for up to ",
        " basic Land card(s), put them into your hand, then shuffle",
    )
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::SearchBasicLand {
            count: n,
            to_play_tapped: false,
        }]);
    }

    // Next spell discount
    if let Some(n) = strip_prefix_suffix(
        s,
        "The next Spell you play this turn costs ",
        " less Neutral or generic Essence",
    )
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::NextSpellDiscount(n)]);
    }

    // Move Gear free
    if s == "you may move one Gear you control to <SELF> without paying its Equip cost" {
        return Some(vec![Effect::MoveGearFree { to_self: true }]);
    }

    // Ready soldiers
    if s == "Ready all soldiers you control" {
        return Some(vec![Effect::ReadyAllFriendlySoldiers]);
    }

    // Damage prevention
    if let Some(n) = strip_prefix_suffix(
        s,
        "Prevent the next ",
        " damage that would be dealt to you or a soldier you control this turn",
    )
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::PreventNextDamage(n)]);
    }
    if s == "Prevent all combat damage that would be dealt to soldiers you control this turn" {
        return Some(vec![Effect::PreventAllFriendlyCombatDamage]);
    }
    if s == "Target attacking soldier becomes unable to deal combat damage this turn" {
        return Some(vec![Effect::PreventCombatDamageFromTarget {
            target: TargetSpec::AttackingSoldier,
        }]);
    }

    // Can't attack or block
    if s == "Target enemy soldier can't attack or block until the end of your next turn" {
        return Some(vec![Effect::PreventAttackOrBlock {
            target: TargetSpec::EnemySoldier,
        }]);
    }
    if let Some(n) = strip_prefix_suffix(
        s,
        "Target enemy soldier with Attack ",
        " or less can't attack or block until the end of your next turn",
    )
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::PreventAttackOrBlock {
            target: TargetSpec::EnemySoldierMaxAttack(n),
        }]);
    }

    // Tap enemy soldiers
    if s == "Tap target enemy soldier" {
        return Some(vec![Effect::TapTarget {
            target: TargetSpec::EnemySoldier,
            freeze: false,
        }]);
    }
    if s == "tap up to two target enemy soldiers" || s == "Tap up to two target enemy soldiers" {
        return Some(vec![Effect::TapTarget {
            target: TargetSpec::UpToEnemySoldiers(2),
            freeze: false,
        }]);
    }
    if let Some(n) = strip_prefix_suffix(s, "Tap up to ", " target enemy soldiers")
        .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::TapTarget {
            target: TargetSpec::UpToEnemySoldiers(n),
            freeze: false,
        }]);
    }

    // Return to hand (bounce)
    if let Some(n) = strip_prefix_suffix(
        s,
        "Return target soldier with cost ",
        " or less to its owner's hand",
    )
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::ReturnToHand {
            target: TargetSpec::SoldierMaxCost(n),
        }]);
    }

    // Return from discard
    if s == "return target Folk soldier from your discard pile to your hand" {
        return Some(vec![Effect::ReturnFromDiscard {
            target: TargetSpec::DiscardFolkSoldier,
            max_count: 1,
        }]);
    }
    if let Some(n) = strip_prefix_suffix(
        s,
        "Return up to ",
        " soldier card(s) from your discard pile to your hand",
    )
    .and_then(|x| x.parse::<u32>().ok())
    {
        return Some(vec![Effect::ReturnFromDiscard {
            target: TargetSpec::DiscardSoldier,
            max_count: n,
        }]);
    }

    // Destroy
    if let Some(rest) = s
        .strip_prefix("Destroy ")
        .or_else(|| s.strip_prefix("destroy "))
    {
        let target = match rest {
            "target Relic" => TargetSpec::Relic,
            "target non-basic Land" => TargetSpec::NonBasicLand,
            "target Shadow soldier" => TargetSpec::ShadowSoldier,
            "target Shadow soldier or target Relic" => TargetSpec::ShadowSoldierOrRelic,
            "target soldier without Skyborne" => TargetSpec::SoldierWithoutSkyborne,
            _ => {
                if let Some(n) =
                    strip_prefix_suffix(rest, "target soldier with Health ", " or less")
                        .and_then(|x| x.parse::<u32>().ok())
                {
                    TargetSpec::SoldierMaxHealth(n)
                } else if let Some(n) =
                    strip_prefix_suffix(rest, "target Shadow soldier with Attack ", " or less")
                        .and_then(|x| x.parse::<u32>().ok())
                {
                    TargetSpec::ShadowSoldierMaxAttack(n)
                } else if let Some(n) = strip_prefix_suffix(
                    rest,
                    "target soldier without Skyborne that has Health ",
                    " or less",
                )
                .and_then(|x| x.parse::<u32>().ok())
                {
                    TargetSpec::SoldierWithoutSkyborneMaxHealth(n)
                } else {
                    return None;
                }
            }
        };
        return Some(vec![Effect::Destroy { target }]);
    }

    // Debuff all enemies
    if let Some(stat_str) = strip_prefix_suffix(s, "Each enemy soldier gets ", " until end of turn")
    {
        let (atk, hp) = parse_stat_pair(stat_str)?;
        return Some(vec![Effect::DebuffAllEnemies { atk, hp }]);
    }

    // Deal damage
    if let Some(rest) = s.strip_prefix("Deal ").or_else(|| s.strip_prefix("deal ")) {
        let (n_str, after) = rest.split_once(" damage to ")?;
        let amount = ValueExpr::Fixed(n_str.parse::<u32>().ok()?);

        // Mass damage
        if after == "each enemy soldier" {
            return Some(vec![Effect::DealDamageToAll {
                amount,
                filter: SoldierFilter::AllEnemies,
                include_players: false,
            }]);
        }
        if after == "each enemy soldier without Skyborne" {
            return Some(vec![Effect::DealDamageToAll {
                amount,
                filter: SoldierFilter::AllEnemiesWithoutSkyborne,
                include_players: false,
            }]);
        }
        if after == "each soldier without Skyborne and to each player" {
            return Some(vec![Effect::DealDamageToAll {
                amount,
                filter: SoldierFilter::AllWithoutSkyborne,
                include_players: true,
            }]);
        }

        // Conditional Shadow bonus damage
        if let Some(shadow_part) = after.strip_prefix("target soldier, or ") {
            if let Some(m) = shadow_part
                .strip_suffix(" damage instead if it is a Shadow soldier")
                .and_then(|x| x.parse::<u32>().ok())
            {
                return Some(vec![Effect::DealDamage {
                    amount,
                    target: TargetSpec::AnySoldier,
                    if_shadow_instead: Some(m),
                    also_damage_controller: 0,
                }]);
            }
        }

        let target = match after {
            "target soldier" => TargetSpec::AnySoldier,
            "target enemy soldier" => TargetSpec::EnemySoldier,
            "target soldier or player" => TargetSpec::SoldierOrPlayer,
            "target opponent" => TargetSpec::Opponent,
            "target tapped soldier" => TargetSpec::TappedSoldier,
            "target attacking or blocking soldier" => TargetSpec::AttackingOrBlockingSoldier,
            "target Shadow soldier" => TargetSpec::ShadowSoldier,
            "target Skyborne soldier" => TargetSpec::SkyborneSoldier,
            _ => return None,
        };
        return Some(vec![Effect::DealDamage {
            amount,
            target,
            if_shadow_instead: None,
            also_damage_controller: 0,
        }]);
    }

    // Create tokens
    if let Some(eff) = try_parse_create_tokens(&lower_first) {
        return Some(vec![eff]);
    }

    // Buff all / Buff target (ending in "until end of turn")
    if let Some(body) = s.strip_suffix(" until end of turn") {
        if let Some(eff) = try_parse_buff(body) {
            return Some(vec![eff]);
        }
    }

    None
}

fn try_parse_create_tokens(s: &str) -> Option<Effect> {
    let rest = s
        .strip_prefix("Create ")
        .or_else(|| s.strip_prefix("create "))?;

    let (count_word, after_count) = rest.split_once(' ')?;
    let count: u32 = match count_word {
        "a" | "one" => 1,
        "two" => 2,
        "three" => 3,
        other => other.parse::<u32>().ok()?,
    };

    let (stats_str, after_stats) = after_count.split_once(' ')?;
    let (atk_s, hp_s) = stats_str.split_once('/')?;
    let attack: i32 = atk_s.parse().ok()?;
    let health: i32 = hp_s.parse().ok()?;

    let (fac_str, after_fac) = after_stats.split_once(' ')?;
    let faction = Faction::parse_single(fac_str)?;

    let tapped = after_fac.contains("that enter play tapped");
    let has_rush = after_fac.contains("with Rush");
    let mut keywords = Vec::new();
    if has_rush {
        keywords.push(Keyword::Rush);
    }
    if after_fac.contains("with Skyborne") {
        keywords.push(Keyword::Skyborne);
    }

    let subtypes = if after_fac.starts_with("Goblin") {
        vec!["Goblin".into()]
    } else if after_fac.starts_with("Elf") {
        vec!["Elf".into()]
    } else if after_fac.starts_with("Human Foot Soldier") {
        vec!["Human".into(), "Foot Soldier".into()]
    } else if after_fac.starts_with("Undead") {
        vec!["Undead".into()]
    } else if after_fac.starts_with("Faerie") {
        vec!["Faerie".into()]
    } else {
        vec![]
    };

    Some(Effect::CreateTokens {
        count,
        attack,
        health,
        faction,
        subtypes,
        keywords,
        tapped,
    })
}

fn try_parse_buff(body: &str) -> Option<Effect> {
    // Group buffs
    if let Some(rest) = body.strip_prefix("Soldiers you control ") {
        let (atk, hp, kw) = parse_buff_verb(rest)?;
        return Some(Effect::BuffAll {
            filter: SoldierFilter::AllFriendly,
            atk,
            hp,
            keyword: kw,
        });
    }
    if let Some(rest) = body.strip_prefix("other soldiers you control ") {
        let (atk, hp, kw) = parse_buff_verb(rest)?;
        return Some(Effect::BuffAll {
            filter: SoldierFilter::OtherFriendly,
            atk,
            hp,
            keyword: kw,
        });
    }
    if let Some(rest) = body.strip_prefix("other attacking soldiers you control ") {
        let (atk, hp, kw) = parse_buff_verb(rest)?;
        return Some(Effect::BuffAll {
            filter: SoldierFilter::OtherAttackingFriendly,
            atk,
            hp,
            keyword: kw,
        });
    }
    if let Some(rest) = body.strip_prefix("Faeries you control ") {
        let (atk, hp, kw) = parse_buff_verb(rest)?;
        return Some(Effect::BuffAll {
            filter: SoldierFilter::FriendlySubtypes(vec!["Faerie".into()]),
            atk,
            hp,
            keyword: kw,
        });
    }
    if let Some(rest) = body.strip_prefix("Shadow soldiers you control ") {
        let (atk, hp, kw) = parse_buff_verb(rest)?;
        return Some(Effect::BuffAll {
            filter: SoldierFilter::FriendlyFaction(Faction::Shadow),
            atk,
            hp,
            keyword: kw,
        });
    }

    // Targeted buffs
    let targets: &[(&str, TargetSpec)] = &[
        ("Target soldier you control ", TargetSpec::FriendlySoldier),
        (
            "Another target soldier you control ",
            TargetSpec::OtherFriendlySoldier,
        ),
        (
            "another target soldier you control ",
            TargetSpec::OtherFriendlySoldier,
        ),
        ("another target soldier ", TargetSpec::OtherFriendlySoldier),
        ("Target attacking soldier ", TargetSpec::AttackingSoldier),
        (
            "Target Shadow soldier you control ",
            TargetSpec::FriendlyShadowSoldier,
        ),
        ("Target Shadow soldier ", TargetSpec::ShadowSoldier),
        ("Target soldier ", TargetSpec::AnySoldier),
        (
            "Target Faerie ",
            TargetSpec::FriendlySubtypeSoldier("Faerie".into()),
        ),
        (
            "Another target Faerie you control ",
            TargetSpec::OtherFriendlySubtypeSoldier("Faerie".into()),
        ),
        (
            "another target Faerie you control ",
            TargetSpec::OtherFriendlySubtypeSoldier("Faerie".into()),
        ),
        ("target enemy soldier ", TargetSpec::EnemySoldier),
        (
            "Up to two target soldiers you control ",
            TargetSpec::UpToFriendlySoldiers(2),
        ),
        (
            "another target Elf you control ",
            TargetSpec::OtherFriendlySubtypeSoldier("Elf".into()),
        ),
        (
            "another target Samurai you control ",
            TargetSpec::OtherFriendlySubtypeSoldier("Samurai".into()),
        ),
        (
            "Target Verdant soldier ",
            TargetSpec::FriendlyFactionSoldier(Faction::Verdant),
        ),
        (
            "Target Frost soldier ",
            TargetSpec::FriendlyFactionSoldier(Faction::Frost),
        ),
        (
            "Target Ember soldier ",
            TargetSpec::FriendlyFactionSoldier(Faction::Ember),
        ),
        (
            "Target Dawn soldier ",
            TargetSpec::FriendlyFactionSoldier(Faction::Dawn),
        ),
    ];

    for (prefix, spec) in targets {
        if let Some(rest) = body.strip_prefix(prefix) {
            let (atk, hp, kw) = parse_buff_verb(rest)?;
            return Some(Effect::BuffTarget {
                target: spec.clone(),
                atk,
                hp,
                keyword: kw,
                alt_if_subtype: None,
            });
        }
    }

    None
}

fn parse_buff_verb(s: &str) -> Option<(i32, i32, Option<Keyword>)> {
    if let Some(rest) = s.strip_prefix("gets ").or_else(|| s.strip_prefix("get ")) {
        return parse_stat_and_keyword(rest);
    }
    if let Some(rest) = s.strip_prefix("gains ").or_else(|| s.strip_prefix("gain ")) {
        if let Some((kw_str, after)) = rest
            .split_once(" and gets ")
            .or_else(|| rest.split_once(" and get "))
        {
            let kw = Keyword::parse(kw_str)?;
            let (atk, hp) = parse_stat_delta(after)?;
            return Some((atk, hp, Some(kw)));
        }
        if let Some(kw) = Keyword::parse(rest) {
            return Some((0, 0, Some(kw)));
        }
    }
    None
}

fn parse_stat_and_keyword(s: &str) -> Option<(i32, i32, Option<Keyword>)> {
    if let Some((left, kw_str)) = s
        .split_once(" and gains ")
        .or_else(|| s.split_once(" and has "))
        .or_else(|| s.split_once(" and have "))
        .or_else(|| s.split_once(" and "))
    {
        if let Some(kw) = Keyword::parse(kw_str) {
            let (atk, hp) = parse_stat_delta(left)?;
            return Some((atk, hp, Some(kw)));
        }
    }
    let (atk, hp) = parse_stat_delta(s)?;
    Some((atk, hp, None))
}

fn parse_stat_delta(s: &str) -> Option<(i32, i32)> {
    if let Some(a_str) = s.strip_suffix(" Attack") {
        let a: i32 = a_str.parse().ok()?;
        return Some((a, 0));
    }
    if let Some(h_str) = s.strip_suffix(" Health") {
        let h: i32 = h_str.parse().ok()?;
        return Some((0, h));
    }
    parse_stat_pair(s)
}

fn parse_stat_pair(s: &str) -> Option<(i32, i32)> {
    let (a_str, h_str) = s.split_once('/')?;
    let a: i32 = a_str.parse().ok()?;
    let h: i32 = h_str.parse().ok()?;
    Some((a, h))
}

fn parse_essence_options(s: &str) -> Option<Vec<EssenceOption>> {
    // Handle Orb of Power special case
    if s == "Add 1 Essence of any type, or add 2 Neutral Essence that can be spent only on Spells" {
        return Some(vec![
            EssenceOption {
                add: vec![EssenceChoice::AnyFaction],
                self_damage: 0,
                spell_only: false,
            },
            EssenceOption {
                add: vec![
                    EssenceChoice::Fixed(EssenceType::Neutral),
                    EssenceChoice::Fixed(EssenceType::Neutral),
                ],
                self_damage: 0,
                spell_only: true,
            },
        ]);
    }

    // Split "Add X, or add Y" or "Add X or Y"
    let body = s.strip_prefix("Add ")?;
    if let Some((left, right)) = body.split_once(", or add ") {
        let mut opts = parse_single_essence_option(left)?;
        opts.extend(parse_single_essence_option(right)?);
        return Some(opts);
    }
    if let Some((left, right)) = body.split_once(" or ") {
        let mut opts = parse_single_essence_option(left)?;
        opts.extend(parse_single_essence_option(right)?);
        return Some(opts);
    }
    parse_single_essence_option(body)
}

fn parse_single_essence_option(s: &str) -> Option<Vec<EssenceOption>> {
    let (ess_part, self_damage) = if let Some((l, r)) = s.split_once(" and take ") {
        let dmg = r.strip_suffix(" damage")?.parse::<u32>().ok()?;
        (l, dmg)
    } else {
        (s, 0)
    };

    // "1 Verdant Essence and 1 Dawn Essence"
    if let Some((a, b)) = ess_part.split_once(" and ") {
        let mut add = parse_essence_chunk(a)?;
        add.extend(parse_essence_chunk(b)?);
        return Some(vec![EssenceOption {
            add,
            self_damage,
            spell_only: false,
        }]);
    }

    let add = parse_essence_chunk(ess_part)?;
    Some(vec![EssenceOption {
        add,
        self_damage,
        spell_only: false,
    }])
}

fn parse_essence_chunk(s: &str) -> Option<Vec<EssenceChoice>> {
    if s == "1 Essence of any type" {
        return Some(vec![EssenceChoice::AnyFaction]);
    }
    let (n_str, rest) = s.split_once(' ')?;
    let n: usize = n_str.parse().ok()?;
    let et_str = rest.strip_suffix(" Essence")?;
    let et = EssenceType::from_pip_char(et_str)?;
    Some(vec![EssenceChoice::Fixed(et); n])
}

fn strip_prefix_suffix<'a>(s: &'a str, prefix: &str, suffix: &str) -> Option<&'a str> {
    s.strip_prefix(prefix)?.strip_suffix(suffix)
}
