//! `gx-front::lower::costred`: the costred lowering family: static abilities that change what spells cost (CR 601.2f, 118.7).
//!
//! Lowered: a `Static` whose one change is `PlayerRule { SpellCost }` with a
//! `Reduce` or `Increase` modifier of constant amounts, affecting "you"
//! (`One(AbilityController)`), "your opponents" (`OpponentsOf`) or every
//! player (`All`), over any spell filter the filter lowering has. A
//! reduction names generic mana (no colour) or one colour that spills into
//! generic when the cost has none of it (CR 118.7c); an increase names
//! mana symbols, generic or one colour each. Refused by shape: an amount
//! that is not a constant (`shape:cost amount`), a coloured reduction that
//! does not spill (`shape:cost spill`), another cost part or symbol
//! (`shape:cost increase`), other players (`PlayerSet::*`) and a static
//! with several changes (`shape:cost changes`). Any other static, and any
//! other player rule, returns `None`: today's path and today's refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{colour, filter, player_set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::costred::{CostMod, Who};
use gx_ir::effect::Mana;
use gx_ir::filter::{Colour, PlayerRef, PlayerSet};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Change::PlayerRule",
    "EffectSubjects::Players",
    "PlayerRule::SpellCost",
    "SpellCostModifier::Reduce",
    "SpellCostModifier::Increase",
    "CostPart::Mana",
    "ManaSymbol::Generic",
    "ManaSymbol::Color",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "costred/1";

/// The key of a one-entry object, and its value.
fn only(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => Some((k.as_str(), x)),
        _ => None,
    }
}

/// The `SpellCost` rule of a change, when it has a modifier this family takes.
fn spell_cost(c: &Value) -> Option<&Value> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    let (k, rule) = only(args(c))?;
    let m = rule.get("modifier")?;
    let (mk, _) = only(m)?;
    (k == "SpellCost" && matches!(mk, "Reduce" | "Increase")).then_some(rule)
}

fn mana_of(c: Colour) -> Mana {
    match c {
        Colour::W => Mana::W,
        Colour::U => Mana::U,
        Colour::B => Mana::B,
        Colour::R => Mana::R,
        Colour::G => Mana::G,
    }
}

fn count(v: &Value) -> Result<u8, Refusal> {
    args(v)
        .int()
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(|| shape("cost amount"))
}

/// The reductions of a `Reduce`: constants, generic or one colour.
fn reductions(m: &Value) -> Result<Vec<(Option<Mana>, u8)>, Refusal> {
    let spill = m.get("spill_into_generic") == Some(&Value::Bool(true));
    let mut out = Vec::new();
    for r in m.get("reductions").and_then(Value::arr).unwrap_or(&[]) {
        if kind(r.get("amount").unwrap_or(&Value::Null)) != Some("Constant") {
            return Err(shape("cost amount"));
        }
        let n = count(r.get("amount").unwrap_or(&Value::Null))?;
        let colour = match r.get("color").and_then(Value::str) {
            None => None,
            Some(c) => Some(mana_of(colour(c).ok_or_else(|| shape("cost colour"))?)),
        };
        // 118.7c: a coloured reduction past the coloured pips reduces
        // generic; the engine has no reduction that does not.
        if colour.is_some() && !spill {
            return Err(shape("cost spill"));
        }
        out.push((colour, n));
    }
    Ok(out)
}

/// The mana symbols of an `Increase`: each generic or one colour.
fn increases(m: &Value) -> Result<Vec<(Option<Mana>, u8)>, Refusal> {
    let mut out = Vec::new();
    for p in m.get("parts").and_then(Value::arr).unwrap_or(&[]) {
        let Some(("Mana", syms)) = only(p) else {
            return Err(shape("cost increase"));
        };
        for s in syms.arr().unwrap_or(&[]) {
            match only(s) {
                Some(("Generic", n)) => out.push((
                    None,
                    n.int()
                        .and_then(|n| u8::try_from(n).ok())
                        .ok_or_else(|| shape("cost amount"))?,
                )),
                Some(("Color", c)) => out.push((
                    Some(mana_of(
                        c.str()
                            .and_then(colour)
                            .ok_or_else(|| shape("cost increase"))?,
                    )),
                    1,
                )),
                _ => return Err(shape("cost increase")),
            }
        }
    }
    Ok(out)
}

/// Whose spells: "you", "your opponents" or everyone.
fn who(affected: &Value) -> Result<Who, Refusal> {
    match player_set(affected)? {
        PlayerSet::One(PlayerRef::You) => Ok(Who::You),
        PlayerSet::Opponents(PlayerRef::You) => Ok(Who::Opponents),
        PlayerSet::All => Ok(Who::All),
        _ => Err(shape("cost players")),
    }
}

fn lower(rule: &Value, affected: &Value) -> Result<Ability, Refusal> {
    let m = rule.get("modifier").unwrap_or(&Value::Null);
    let (mk, body) = only(m).ok_or_else(|| shape("cost modifier"))?;
    let increase = mk == "Increase";
    let pips = if increase {
        increases(body)?
    } else {
        reductions(body)?
    };
    Ok(Ability::CostMod(Box::new(CostMod {
        who: who(affected)?,
        spells: filter(rule.get("spells").unwrap_or(&Value::Null))?,
        pips,
        increase,
    })))
}

/// The ability a `Static` ability's arguments `x` lower to when it changes
/// spell costs, or `None` for today's path (`super::statics::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    if kind(x) != Some("Ordinary") {
        return None;
    }
    let changes = x.get("changes").and_then(Value::arr)?;
    let rules = changes.iter().map(spell_cost).collect::<Option<Vec<_>>>()?;
    let affected = x.get("affected").and_then(|a| a.get("Players"))?;
    // The static is this family's: a key it does not read refuses, never
    // drops (TC1-I363). Its own list, so a key `statics` learns to read
    // still refuses here until this family lowers it too.
    if let Err(e) = super::statics::check_keys(x, &["kind", "affected", "changes"]) {
        return Some(Err(e));
    }
    Some(match rules.as_slice() {
        [rule] => lower(rule, affected),
        _ => Err(shape("cost changes")),
    })
}
