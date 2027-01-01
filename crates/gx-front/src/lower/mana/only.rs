//! `gx-front::lower::mana::only`: how mana may be spent (CR 106.6, 118.12): `ManaMore::only`, one [`Only`] of the
//! spells it casts, the sources whose abilities it activates, another cost it pays, and whether it is those or all
//! but those. What the engine can't test of it the compile refuses (`engine:mana restriction`).
//! Design: [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::filter;
use super::super::{Refusal, kind, shape};
use super::field;
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, Relation};
use gx_ir::mana::{Gives, Only, Purpose, Sources};

/// The restriction `r` says, or `None` when it is of no kind this reader knows.
pub(super) fn read(r: &Value) -> Option<Result<Only, Refusal>> {
    let Some([(k, v)]) = r.obj() else {
        return None;
    };
    if k == "All" {
        return shielded(v);
    }
    let one = std::slice::from_ref(r);
    let (clauses, not) = match k.as_str() {
        "Not" => (std::slice::from_ref(v), true),
        "Either" => (v.arr()?, false),
        "CastSpell" | "ActivateAbility" | "Purpose" => (one, false),
        "Persists" => return Some(Err(shape("mana persists"))),
        "SpendAs" => return Some(Err(shape("spend as"))),
        _ => return None,
    };
    let mut only = Only {
        not,
        ..Only::default()
    };
    Some(
        clauses
            .iter()
            .try_for_each(|c| clause(c, &mut only))
            .map(|()| only),
    )
}

/// The restriction with "and that spell can't be countered" beside it (CR 101.2, 106.6).
fn shielded(v: &Value) -> Option<Result<Only, Refusal>> {
    let [limit, mark] = v.arr()? else {
        return None;
    };
    let x = mark.get("SpentGives")?;
    // "That spell" is the one the mana may be spent on.
    let that = kind(field(x, "spells")) == Some("Any");
    let gives = super::given(x).and_then(|g| match g {
        Gives::CantBeCountered if that => Ok(true),
        _ => Err(shape("mana when spent")),
    });
    let only = read(limit)?;
    Some(gives.and_then(|uncounterable| {
        only.map(|only| Only {
            uncounterable,
            ..only
        })
    }))
}

/// The production of the `AddMana` arguments `a` with the restriction `only` on what it makes, for one that is no
/// list of units: a choice of other than the five colours, or a count (CR 106.1, 106.4). `None` for any other.
pub(super) fn wrapped(a: &Value, only: &Only) -> Option<Result<Effect, Refusal>> {
    let made = super::made(&super::persist::unrestricted(a)?);
    let of = match &made {
        Ok(Effect::AddManaChoice { colours, .. }) => colours != &super::FIVE,
        Ok(Effect::AddManaCounted { .. } | Effect::AddManaCountedEach { .. }) => true,
        _ => false,
    };
    of.then(|| made.map(|e| Effect::AddManaOnly(Box::new(e), Box::new(only.clone()))))
}

/// Adds the clause `c` to `only`. Two clauses of spells, or two of abilities, have no place.
fn clause(c: &Value, only: &mut Only) -> Result<(), Refusal> {
    let bad = || shape("mana restriction");
    let Some([(k, v)]) = c.obj() else {
        return Err(bad());
    };
    let twice = match k.as_str() {
        "CastSpell" => only.spells.replace(spell(v)?).is_some(),
        "ActivateAbility" => {
            super::super::statics::check_keys(v, &["permanents_only", "sources"])?;
            let Value::Bool(here) = field(v, "permanents_only") else {
                return Err(bad());
            };
            let from = Sources {
                of: filter(field(v, "sources"))?,
                any_zone: !here,
            };
            only.abilities.replace(from).is_some()
        }
        "Purpose" => {
            only.purposes.push(purpose(v)?);
            false
        }
        "Persists" => return Err(shape("mana persists")),
        "WhenSpent" | "SpentOn" | "SpentGives" => return Err(shape("mana when spent")),
        "SpendAs" => return Err(shape("spend as")),
        _ => return Err(bad()),
    };
    if twice { Err(bad()) } else { Ok(()) }
}

/// The spells `v` that a restriction names. The release writes "your commander" as the state alone, without
/// whose it is, and no card says "a commander" there: it is the one its player owns (CR 903.3).
fn spell(v: &Value) -> Result<Filter, Refusal> {
    Ok(match filter(v)? {
        Filter::Commander => Filter::AllOf(vec![Filter::Commander, Filter::Owner(Relation::You)]),
        f => f,
    })
}

/// The other cost that `v` names.
fn purpose(v: &Value) -> Result<Purpose, Refusal> {
    Ok(match v.str() {
        Some("XCost") => Purpose::XCost,
        Some("CumulativeUpkeep") => Purpose::CumulativeUpkeep,
        Some("Foretell") => Purpose::Foretell,
        Some("DisturbCost") => Purpose::Disturb,
        Some("ClassLevel") => Purpose::ClassLevel,
        Some("UnlockDoor") => Purpose::UnlockDoor,
        _ => match v.obj() {
            Some([(k, f)]) if k == "TurnFaceUp" => Purpose::TurnFaceUp(filter(f)?),
            Some([(k, w)]) if k == "AbilityKeyword" => match w.str() {
                Some("Equip") => Purpose::Equip,
                Some("PowerUp") => Purpose::PowerUp,
                _ => return Err(shape("mana purpose")),
            },
            Some([(k, t)]) if k == "CostContaining" && colourless(t) => Purpose::CostWithColourless,
            _ => return Err(shape("mana purpose")),
        },
    })
}

/// Whether the term `t` is the symbol {C}.
fn colourless(t: &Value) -> bool {
    let a = super::args(t);
    kind(t) == Some("Term")
        && field(a, "family").str() == Some("ManaSymbol")
        && field(a, "form").str() == Some("ManaCostC")
        && field(a, "operands").arr().is_some_and(<[_]>::is_empty)
}
