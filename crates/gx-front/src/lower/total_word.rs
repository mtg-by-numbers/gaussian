//! `gx-front::lower::total_word`: which target words of `lanes::m1_t4` have a
//! variable count ("X target", "up to X target", "any number of target") and
//! the total cap an "any number of" word may carry (CR 601.2c, 107.3a).

use crate::json::Value;
use gx_ir::effect::{TotalCap, TotalProp};

/// How a variable-count word's number of targets is fixed (CR 601.2c, 107.3a).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::lower) enum Var {
    /// "X target ...".
    ExactX,
    /// "up to X target ...".
    UpToX,
    /// "any number of target ...".
    Any,
}

/// The variable count of target spec `t` (a plain object word: no chooser,
/// constraint or division) that this lane lowers in a spell.
pub(in crate::lower) fn variable(t: &Value) -> Option<Var> {
    variable_with(t, None)
}

/// The "total mana value or power N or less" constraint of target spec `t`
/// (CR 601.2c): its property and cap, the one constraint it has. N is a
/// number or the cast X of the source; an announced X only off a trigger
/// (`triggered`: its X is not announced, CR 603.3d). Or the constraint that compares each target of
/// the word with each ([`compared`]).
pub(in crate::lower) fn total_of(t: &Value, triggered: bool) -> Option<(TotalProp, TotalCap)> {
    let [c] = t.get("constraints")?.arr()? else {
        return None;
    };
    if let Some(row) = compared(t, c) {
        return Some(row);
    }
    let tp = c.get("TotalProperty")?;
    if tp.get("comparison")?.str()? != "LessOrEqual" {
        return None;
    }
    Some((
        prop_of(tp.get("property")?.str()?)?,
        cap_of(tp.get("amount")?, triggered)?,
    ))
}

/// The constraint `c` of a word of cards or permanents `t` by which its targets have different names
/// (CR 201.2b) or mana values, are controlled by different players or have equal toughness: the property and how it
/// compares. Two targets of different players are the filter of the second ([`shared`]).
fn compared(t: &Value, c: &Value) -> Option<(TotalProp, TotalCap)> {
    let same = |p: &Value| p.str() == Some("Toughness");
    match c.str() {
        Some("DifferentNames") => Some((TotalProp::Name, TotalCap::Apart)),
        Some("DifferentControllers") if apart(t) && shared(t).is_none() => {
            Some((TotalProp::Controller, TotalCap::Apart))
        }
        None if c.get("CommonProperty").is_some_and(same) => {
            Some((TotalProp::Toughness, TotalCap::Alike))
        }
        None if c.get("DifferentProperty")?.str() == Some("ManaValue") => {
            Some((TotalProp::ManaValue, TotalCap::Apart))
        }
        _ => None,
    }
}

/// The characteristic a total sums (CR 202.3, 208.1); a wrong one is swapped.
fn prop_of(name: &str) -> Option<TotalProp> {
    let swapped = crate::toggle::on("total-prop-swapped"); // wrong, CR 601.2c
    match (name, swapped) {
        ("ManaValue", false) | ("Power", true) => Some(TotalProp::ManaValue),
        ("Power", false) | ("ManaValue", true) => Some(TotalProp::Power),
        _ => None,
    }
}

/// The cap of a total: a number, the cast X of the source, or off a spell or
/// ability the X it announces (CR 107.3a, 107.3m).
fn cap_of(a: &Value, triggered: bool) -> Option<TotalCap> {
    match a.get("kind")?.str()? {
        "Constant" => {
            let n = u16::try_from(a.get("args")?.int()?).ok()?;
            let plus = crate::toggle::on("total-cap-plus-one"); // wrong, CR 601.2c
            Some(TotalCap::Fixed(n + u16::from(plus)))
        }
        x @ ("CastX" | "AnnouncedX") if x == "CastX" || !triggered => {
            let src = x == "AnnouncedX" || a.get("args")?.get("kind")?.str()? == "Source";
            let zero = crate::toggle::on("total-cap-x-zero"); // wrong, CR 107.3m
            src.then_some(if zero {
                TotalCap::Fixed(0)
            } else {
                TotalCap::X
            })
        }
        // CR 603.12, 706.4: a reflexive trigger's carried amount (die roll) rides in `event_n`.
        "Performed" if triggered && a.get("effect").and_then(Value::int) == Some(255) => {
            Some(TotalCap::X)
        }
        _ => None,
    }
}

/// What the targets of one word have in common, by its one constraint (CR 601.2c). Each later
/// target compares with the first ([`share`]), which says it for all of an owner, and for two
/// targets of anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::lower) enum Shared {
    /// "From a single graveyard" (CR 400.3): their owner.
    Owner,
    /// "Two target ... controlled by different players".
    Apart,
    /// "Any other target": a target of its own beside an earlier one (CR 115.3).
    Another,
    /// "Two target ... that share" a property of this name, or that share none (`false`).
    Property(&'static str, bool),
}

/// The [`Shared`] of target spec `t`; `None` for no constraint or any other.
pub(in crate::lower) fn shared(t: &Value) -> Option<Shared> {
    let Some([one]) = t.get("constraints").and_then(Value::arr) else {
        return None;
    };
    let zones = (t.get("kind").and_then(|k| k.get("Object"))).and_then(|o| o.get("zones"));
    if one.str().is_some() {
        let n = |k| t.get("count")?.get(k)?.get("args")?.int();
        let two = n("Exactly").or_else(|| n("UpTo")) == Some(2);
        return (two && apart(t)).then_some(Shared::Apart);
    }
    let (name, some) = match one.get("CommonProperty") {
        Some(p) => (p.str()?, true),
        None => (one.get("NoCommonProperty")?.str()?, false),
    };
    let two = || {
        let n = t.get("count")?.get("Exactly")?;
        (n.get("kind")?.str()? == "Constant").then(|| n.get("args")?.int())?
    };
    match (name, some, zones.and_then(Value::arr)?) {
        ("Owners", true, [z]) if z.str() == Some("Graveyard") => Some(Shared::Owner),
        ("CardTypes", true, _) if two() == Some(2) => Some(Shared::Property("CardTypes", true)),
        ("CreatureTypes", _, _) if two() == Some(2) => {
            Some(Shared::Property("CreatureTypes", some))
        }
        _ => None,
    }
}

/// Whether the targets of spec `t` have different controllers, or lie in different players'
/// graveyards (CR 108.4a), by its one constraint.
pub(in crate::lower) fn apart(t: &Value) -> bool {
    let of = || {
        let [one] = t.get("constraints")?.arr()? else {
            return None;
        };
        let [zone] = t.get("kind")?.get("Object")?.get("zones")?.arr()? else {
            return None;
        };
        Some((one.str()?, zone.str()?))
    };
    matches!(
        of(),
        Some(("DifferentControllers", "Battlefield") | ("DifferentOwners", "Graveyard"))
    )
}

/// The qualities of "for each [quality], up to one target ... of that quality" over colours: one
/// optional target for each, no object twice (CR 115.3, 601.2c), by the one constraint of spec `t`.
pub(in crate::lower) fn one_each(t: &Value) -> Option<&[Value]> {
    let [one] = t.get("constraints")?.arr()? else {
        return None;
    };
    let of = one.get("OneForEach")?.arr()?;
    let plain = |k: &str| t.get(k).is_none_or(Value::is_null);
    let colour = |v: &Value| v.get("kind").and_then(Value::str) == Some("Color");
    let n = crate::lower::constant(t.get("count")?.get("UpTo")?)?;
    (t.get("kind")?.get("Object").is_some()
        && plain("chooser")
        && plain("distribute")
        && of.iter().all(colour)
        && usize::try_from(n) == Ok(of.len()))
    .then_some(of)
}

/// Makes `t`, a copy of the spec at slot `slot` with the qualities `of` ([`one_each`]), its place `p`: a
/// target of quality `p` other than those before it.
pub(in crate::lower) fn nth_quality(t: &mut Value, slot: usize, (of, p): (&[Value], usize)) {
    let quality = of.get(p).cloned();
    if !crate::toggle::on("one-for-each-any-quality") {
        also(t, quality);
    }
    also(
        t,
        (0..p).map(|j| node("Not", node("SameObject", target(slot, j)))),
    );
}

/// Adds the filters `more` to the filter of target spec `t`.
fn also(t: &mut Value, more: impl IntoIterator<Item = Value>) {
    if let Value::Obj(fields) = t
        && let Some((_, v)) = fields.iter_mut().find(|(k, _)| k == "filter")
    {
        let own = core::mem::replace(v, Value::Null);
        *v = node(
            "AllOf",
            Value::Arr(core::iter::once(own).chain(more).collect()),
        );
    }
}

fn obj(kv: Vec<(&str, Value)>) -> Value {
    Value::Obj(kv.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn node(k: &str, a: Value) -> Value {
    obj(vec![("kind", Value::Str(k.into())), ("args", a)])
}

/// Target `index` of the word at slot `slot`.
fn target(slot: usize, index: usize) -> Value {
    let place = vec![
        ("slot", Value::Int(slot as i64)),
        ("index", Value::Int(index as i64)),
    ];
    node("Target", obj(place))
}

/// Adds to target spec `t`, a later target of the word at slot `slot`, what it has in common
/// with the first target of the word: its controller (a card in a graveyard: its owner, CR
/// 108.4a) or the property, as the filter `Alike` ([`super::shares::ALIKE`]).
pub(in crate::lower) fn share(t: &mut Value, slot: usize, how: Shared) {
    let first = target(slot, 0);
    let same = match how {
        Shared::Owner => node("ControlledBy", node("One", node("ControllerOf", first))),
        Shared::Apart => {
            let same = node("ControlledBy", node("One", node("ControllerOf", first)));
            node("Not", same)
        }
        Shared::Another => node("Not", node("SameObject", first)),
        Shared::Property(p, some) => {
            let args = vec![
                ("property", Value::Str(p.into())),
                ("with", first),
                ("some", Value::Bool(some)),
            ];
            node(super::shares::ALIKE, obj(args))
        }
    };
    also(t, [same]);
}

/// [`variable`], and with `Some(triggered)` an "any number of target" object
/// word that carries one [`total_of`] constraint.
pub(in crate::lower) fn variable_with(t: &Value, totals: Option<bool>) -> Option<Var> {
    let c = t.get("count")?;
    let x = |v: &Value| v.get("kind").and_then(Value::str) == Some("AnnouncedX");
    let var = if c.str() == Some("AnyNumber") {
        Var::Any
    } else if c.get("Exactly").is_some_and(x) {
        Var::ExactX
    } else if c.get("UpTo").is_some_and(x) {
        Var::UpToX
    } else {
        return None;
    };
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    let object = t.get("kind")?.get("Object").is_some();
    let kind_ok = object
        || t.get("kind")?.str() == Some("DamageRecipient")
        || (var == Var::Any && t.get("kind")?.str() == Some("Player"));
    let totaled = var == Var::Any && object && totals.is_some_and(|tr| total_of(t, tr).is_some());
    (kind_ok && plain("chooser") && (plain("constraints") || totaled) && plain("distribute"))
        .then_some(var)
}
