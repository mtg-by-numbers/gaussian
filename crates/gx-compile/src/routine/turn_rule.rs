//! `gx-compile::routine::turn_rule`: a player rule for the turn (CR 611.2a,
//! 305.2, 702.11c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `TurnRule(Rule::ExtraLands(n))` | `GRANT_RULE #EXTRA_LANDS, #n` | 305.2 |
//! | `TurnRule(Rule::Hexproof)` | `GRANT_RULE #HEXPROOF, #0` | 702.11c |
//! | `TurnRuleUntilYourNextTurn(Rule::Hexproof)` | `GRANT_RULE #(HEXPROOF \| UNTIL_NEXT_TURN), #0` | 611.2a, 500.1 |
//! | `TurnRule(Rule::FlashSpells(f))` | `GRANT_RULE #FLASH_FOR, #n` | 601.3e |
//! | `TurnRule(Rule::CastFromGraveyard(f))` | `GRANT_RULE #CAST_FROM_GRAVE, #n` | 601.3 |
//! | `TurnRule(Rule::SpellsCantBeCountered(f, next))` | `GRANT_RULE #operand(CANT_BE_COUNTERED or NEXT_SPELL), #mask` | 101.2, 611.2a |
//! | `TurnRule(Rule::NextSpellFlash(f))` | `GRANT_RULE #operand(NEXT_SPELL), #(mask \| AS_FLASH)`; of the chosen creature type the mask is 0 | 601.3e, 611.2a, 607.2d |
//!
//! The one instruction records the rule for the ability's controller until the
//! turn ends (`gx-core`'s `marks::link::TURN_RULE`); the readers of the rule
//! (`control::land::limit`) add it to the rules of the permanents the seat
//! controls. A flash row's number `n` is the spell filter: 1 for any spell, 2
//! plus the card type's signature bit for the spells of one type; any other
//! filter refuses as `engine:turn rule flash filter`. A rule for the rest of
//! the game is an ability the player has (`crate::effects::seat`). Any other
//! rule refuses as `engine:turn rule`, as does the same rule given twice by one
//! resolution (it has one row).

use super::Text;
use crate::filter::{Refusal, type_bit};
use gx_ir::filter::{CardType, Filter};
use gx_ir::rule::Rule;
use gx_prog::player_rule::{UNTIL_NEXT_TURN, kind, operand, spells as mask};

/// Compiles the rule `r` into `t`: for the turn, or (`until`) until its
/// controller's next turn begins (CR 611.2a, 500.1).
pub(super) fn line(r: &Rule, until: bool, t: &mut Text<'_>) -> Result<(), Refusal> {
    match r {
        // Only the rule the readers can see past the turn's end is lowered.
        _ if until && !matches!(r, Rule::Hexproof) => Err("engine:turn rule".to_owned()),
        // Zero more lands is no rule (`player_rule::one` refuses it too).
        Rule::ExtraLands(n) if *n > 0 => {
            let line = format!("GRANT_RULE #{}, #{n}", kind::EXTRA_LANDS);
            // One resolution owns one row of a kind: a second grant of it
            // would be a row of the same owner and value, so it is refused.
            let same = format!("GRANT_RULE #{},", kind::EXTRA_LANDS);
            if t.lines.iter().any(|l| l.starts_with(&same)) {
                return Err("engine:turn rule given twice".to_owned());
            }
            t.lines.push(line);
            Ok(())
        }
        Rule::Hexproof => {
            let code = u16::from(kind::HEXPROOF) | if until { UNTIL_NEXT_TURN } else { 0 };
            let same = format!("GRANT_RULE #{code},");
            if t.lines.iter().any(|l| l.starts_with(&same)) {
                return Err("engine:turn rule given twice".to_owned());
            }
            t.lines.push(format!("GRANT_RULE #{code}, #0"));
            Ok(())
        }
        // CR 601.3e: the filter is the row's number.
        Rule::FlashSpells(f) => {
            let n = match f {
                Filter::Any => 1,
                Filter::Type(c) => 2 + type_bit(*c),
                _ => return Err("engine:turn rule flash filter".to_owned()),
            };
            let same = format!("GRANT_RULE #{},", kind::FLASH_FOR);
            if t.lines.iter().any(|l| l.starts_with(&same)) {
                return Err("engine:turn rule given twice".to_owned());
            }
            t.lines
                .push(format!("GRANT_RULE #{}, #{n}", kind::FLASH_FOR));
            Ok(())
        }
        // CR 601.3, 611.2a: casting spells from your graveyard this turn.
        // `n` is 1 for any spell, or `1 + subtype_id` (2..=255) for one subtype.
        Rule::CastFromGraveyard(f) => {
            let n = match f {
                Filter::Any => 1u8,
                Filter::Subtype(name) => {
                    let id = t.st.id(name)?;
                    u8::try_from(id)
                        .ok()
                        .and_then(|x| x.checked_add(1))
                        .ok_or_else(|| "compile:turn rule subtype".to_owned())?
                }
                _ => return Err("engine:turn rule cast filter".to_owned()),
            };
            let same = format!("GRANT_RULE #{},", kind::CAST_FROM_GRAVE);
            if t.lines.iter().any(|l| l.starts_with(&same)) {
                return Err("engine:turn rule given twice".to_owned());
            }
            t.lines
                .push(format!("GRANT_RULE #{}, #{n}", kind::CAST_FROM_GRAVE));
            Ok(())
        }
        Rule::SpellsCantBeCountered(f, next) => shield_line(f, *next, t),
        // CR 607.2d: the engine keeps the type beside the row, as the source may leave.
        Rule::NextSpellFlash(Filter::ChosenType) => {
            spells_line(kind::NEXT_SPELL, mask::AS_FLASH, t)
        }
        Rule::NextSpellFlash(f) => {
            let n = spells(f).ok_or_else(|| "engine:turn rule spell filter".to_owned())?;
            spells_line(kind::NEXT_SPELL, n | mask::AS_FLASH, t)
        }
        Rule::NextSpell {
            filter,
            flash,
            uncounterable,
            plus_one,
            from_hand_to_hand,
        } => next_spell_line(
            filter,
            (*flash, *uncounterable, *plus_one, *from_hand_to_hand),
            t,
        ),
        _ => Err("engine:turn rule".to_owned()),
    }
}

/// CR 601.3e, 101.2, 614.1c, 608.2n: a next-spell rule with its rider bits.
fn next_spell_line(
    filter: &Filter,
    (flash, uncounterable, plus_one, from_hand_to_hand): (bool, bool, bool, bool),
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mut n = spells(filter).ok_or_else(|| "engine:turn rule spell filter".to_owned())?;
    if flash {
        n |= mask::AS_FLASH;
    }
    if uncounterable {
        n |= mask::UNCOUNTERABLE;
    }
    if plus_one {
        n |= mask::PLUS_ONE;
    }
    if from_hand_to_hand {
        n |= mask::HAND_TO_HAND;
    }
    spells_line(kind::NEXT_SPELL, n, t)
}

/// CR 101.2, 611.2a: the spells covered can't be countered; the number is the mask of them.
fn shield_line(f: &Filter, next: bool, t: &mut Text<'_>) -> Result<(), Refusal> {
    let n = spells(f).ok_or_else(|| "engine:turn rule spell filter".to_owned())?;
    let kind = if next {
        kind::NEXT_SPELL
    } else {
        kind::CANT_BE_COUNTERED
    };
    spells_line(kind, n, t)
}

/// The instruction that gives the rule `kind` about the spells of the number `n`.
fn spells_line(kind: u8, n: u16, t: &mut Text<'_>) -> Result<(), Refusal> {
    let line = format!("GRANT_RULE #{}, #{n}", operand(kind));
    // One resolution owns one row of a kind and number.
    if t.lines.contains(&line) {
        return Err("engine:turn rule given twice".to_owned());
    }
    t.lines.push(line);
    Ok(())
}

/// The mask of the spells `f` passes (`gx_prog::player_rule::spells`): every spell, or some of the
/// card types creature, instant and sorcery.
fn spells(f: &Filter) -> Option<u16> {
    match f {
        Filter::Any => Some(mask::ANY),
        Filter::Type(CardType::Creature) => Some(mask::CREATURE),
        Filter::Type(CardType::Instant) => Some(mask::INSTANT),
        Filter::Type(CardType::Sorcery) => Some(mask::SORCERY),
        Filter::AnyOf(all) => all.iter().try_fold(0, |n, f| Some(n | spells(f)?)),
        _ => None,
    }
}
