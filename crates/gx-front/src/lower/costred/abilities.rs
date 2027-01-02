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

/// The `ActivationCost` rule of the change `c`, or its `KeywordCost` rule about a special action.
pub(super) fn rule(c: &Value) -> Option<&Value> {
    let (k, rule) = only(args(c)).filter(|_| kind(c) == Some("PlayerRule"))?;
    (k == "ActivationCost" || k == "KeywordCost" && special(rule).is_some()).then_some(rule)
}

/// The special action whose cost the `KeywordCost` rule `rule` is about (CR 116.2k, 116.2m).
fn special(rule: &Value) -> Option<AbilitySort> {
    match rule.get("keyword")?.str()? {
        "Plot" => Some(AbilitySort::Plot),
        "Unlock" => Some(AbilitySort::Unlock),
        _ => None,
    }
}

/// What an `ActivationCost` is about, read term by term.
#[derive(Default)]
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

/// The generic mana of a change, whether it is added, and how it scales.
fn amount(change: &Value) -> Result<(Pips, bool, Scale), Refusal> {
    if let Some(n) = reduce_generic(change) {
        return Ok((vec![(None, n)], false, Scale::Fixed));
    }
    let refused = || shape("ability cost change");
    if let Some(("ReduceX", v)) = only(change) {
        // "cost {X} less ... where X is ...": one generic mana for each of the times.
        let x = v
            .get("amount")
            .and_then(|a| (kind(a) == Some("List")).then(|| args(a).arr()).flatten())
            .and_then(|a| match a {
                [one] => {
                    let t = args(one);
                    (kind(one) == Some("Vocabulary")
                        && t.get("family").and_then(Value::str) == Some("CostReductionSymbolX")
                        && t.get("form").and_then(Value::str) == Some("CostReduceX"))
                    .then_some(())
                }
                _ => None,
            });
        if x.is_none() {
            return Err(refused());
        }
        let times = v.get("times").unwrap_or(&Value::Null);
        let scale = super::scale(crate::lower::filter::number(times)?)?;
        return Ok((vec![(None, 1)], false, scale));
    }
    let Some(("Increase", v)) = only(change) else {
        return Err(refused());
    };
    if kind(v) == Some("Cost") {
        return increases(args(v)).map(|p| (p, true, Scale::Fixed));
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
    n.map(|n| (vec![(None, n)], true, Scale::Fixed))
        .ok_or_else(refused)
}

/// The floor of the change `rule` (CR 601.2f): 0 when absent, else a positive number of mana.
fn floor_of(rule: &Value) -> Result<u8, Refusal> {
    let v = rule.get("floor").unwrap_or(&Value::Null);
    if crate::lower::statics::is_inert(v) {
        return Ok(0);
    }
    v.uint()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| shape("ability cost floor"))
}

/// What a `KeywordCost` rule about a special action is about: each card plotted from a hand (CR 702.170a), each
/// door unlocked (CR 709.5e).
fn acting(rule: &Value) -> Result<Which, Refusal> {
    let keys = ["cards", "change", "first_each_turn", "keyword", "per"];
    crate::lower::statics::check_keys(rule, &keys)?;
    let any = rule.get("cards").and_then(kind) == Some("Any");
    let each = rule.get("first_each_turn") == Some(&Value::Bool(false));
    if !any || !each || rule.get("per").is_some_and(|p| !p.is_null()) {
        return Err(shape("keyword cost"));
    }
    Ok(Which {
        sort: special(rule),
        ..Which::default()
    })
}

/// The ability of the one rule `rule` about the players `affected`.
pub(super) fn lower(rule: &Value, affected: &Value) -> Result<Ability, Refusal> {
    let of = if rule.get("keyword").is_some() {
        acting(rule)?
    } else {
        crate::lower::statics::check_keys(rule, &["abilities", "change", "floor"])?;
        which(rule.get("abilities").unwrap_or(&Value::Null))?
    };
    let (pips, increase, scale) = amount(rule.get("change").unwrap_or(&Value::Null))?;
    let floor = floor_of(rule)?;
    let scale = match floor {
        0 => scale,
        f => Scale::Floored(Box::new(scale), f),
    };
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
        scale,
        coloured_only: false,
        cond: None,
    })))
}
