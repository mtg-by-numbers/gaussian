//! `gx-front::lower::costred::abilities`: a change of what activated abilities cost (CR 601.2f, 602.2b, 118.7): the
//! release's `ActivationCost` rule as the [`CostMod`] that a change of spell costs is, with [`Priced::Abilities`].
//!
//! Which abilities: of a keyword or loyalty abilities (`OnStack`), all but mana abilities, those of some sources
//! (`AbilityOf`) and those that target an object (`TargetsAny`). Refused by shape: any other term, a source and a
//! target together, a cost part that is not generic mana, an amount that is counted and a floor.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{increases, only, who};
use crate::json::Value;
use crate::lower::filter::filter;
use crate::lower::player_rule::reduce_generic;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::{Ability, AbilitySort};
use gx_ir::casting::Pips;
use gx_ir::costred::{CostMod, Priced, Scale};
use gx_ir::filter::Filter;

/// The `ActivationCost` rule of the change `c`.
pub(super) fn rule(c: &Value) -> Option<&Value> {
    let (k, rule) = only(args(c)).filter(|_| kind(c) == Some("PlayerRule"))?;
    (k == "ActivationCost").then_some(rule)
}

/// What an `ActivationCost` is about, read term by term.
struct Which {
    sort: Option<AbilitySort>,
    /// Mana abilities are among them (CR 605.1a).
    mana: bool,
    sources: Option<Filter>,
    targets: Option<Filter>,
}

/// The sort of the abilities `v` names on the stack, and whether a mana ability can be of it: none has a target or
/// a loyalty cost, and ninjutsu adds no mana (CR 605.1a). No power-up ability of the pool adds any: one that did is
/// refused by name (`engine:power-up mana ability`).
fn sort(v: &Value) -> Option<(AbilitySort, bool)> {
    if v.str() == Some("Loyalty") {
        return Some((AbilitySort::Loyalty, false));
    }
    let ("Keyword", k) = only(v)? else {
        return None;
    };
    Some(match k.str()? {
        "Equip" => (AbilitySort::Equip, false),
        "Ninjutsu" => (AbilitySort::Ninjutsu, false),
        "PowerUp" => (AbilitySort::PowerUp, false),
        "Exhaust" => (AbilitySort::Exhaust, true),
        "Boast" => (AbilitySort::Boast, true),
        _ => return None,
    })
}

fn which(v: &Value) -> Result<Which, Refusal> {
    let mut out = Which {
        sort: None,
        mana: true,
        sources: None,
        targets: None,
    };
    let one = [v.clone()];
    let terms = match kind(v) {
        Some("AllOf") => args(v).arr().unwrap_or_default(),
        _ => &one,
    };
    let refused = || shape("ability cost abilities");
    for t in terms {
        let x = args(t);
        match kind(t) {
            Some("OnStack") if out.sort.is_none() => {
                let (sort, mana) = sort(x).ok_or_else(refused)?;
                (out.sort, out.mana) = (Some(sort), out.mana && mana);
            }
            Some("Not") if kind(x) == Some("OnStack") && args(x).str() == Some("Mana") => {
                out.mana = false;
            }
            Some("AbilityOf") if out.sources.is_none() => out.sources = Some(filter(x)?),
            Some("TargetsAny") if out.targets.is_none() => match filter(t)? {
                f @ Filter::HasTargetMatching(_) => (out.targets, out.mana) = (Some(f), false),
                _ => return Err(refused()),
            },
            _ => return Err(refused()),
        }
    }
    Ok(out)
}

/// The generic mana of a change, and whether it is added.
fn amount(change: &Value) -> Result<(Pips, bool), Refusal> {
    if let Some(n) = reduce_generic(change) {
        return Ok((vec![(None, n)], false));
    }
    let refused = || shape("ability cost change");
    let Some(("Increase", v)) = only(change) else {
        return Err(refused());
    };
    if kind(v) == Some("Cost") {
        return increases(args(v)).map(|p| (p, true));
    }
    let t = args(v);
    let generic = kind(v) == Some("Term")
        && t.get("family").and_then(Value::str) == Some("ManaSymbol")
        && t.get("form").and_then(Value::str) == Some("ManaCostGeneric");
    let n = match t.get("operands").and_then(Value::arr) {
        Some([n]) if generic && kind(n) == Some("Integer") => args(n).int(),
        _ => None,
    };
    let n = n.and_then(|n| u8::try_from(n).ok()).filter(|n| *n > 0);
    n.map(|n| (vec![(None, n)], true)).ok_or_else(refused)
}

/// The ability of the one rule `rule` about the players `affected`.
pub(super) fn lower(rule: &Value, affected: &Value) -> Result<Ability, Refusal> {
    crate::lower::statics::check_keys(rule, &["abilities", "change"])?;
    let of = which(rule.get("abilities").unwrap_or(&Value::Null))?;
    let (pips, increase) = amount(rule.get("change").unwrap_or(&Value::Null))?;
    let spells = match (of.sources, of.targets) {
        (None, None) => Filter::Any,
        (Some(f), None) | (None, Some(f)) => f,
        // Read of two objects at once.
        (Some(_), Some(_)) => return Err(shape("ability cost source and target")),
    };
    Ok(Ability::CostMod(Box::new(CostMod {
        of: Priced::Abilities {
            sort: of.sort,
            mana: of.mana,
        },
        who: who(affected)?,
        spells,
        pips,
        increase,
        scale: Scale::Fixed,
        coloured_only: false,
        cond: None,
    })))
}
