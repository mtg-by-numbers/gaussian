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
/// (`triggered`: its X is not announced, CR 603.3d).
pub(in crate::lower) fn total_of(t: &Value, triggered: bool) -> Option<(TotalProp, TotalCap)> {
    let [c] = t.get("constraints")?.arr()? else {
        return None;
    };
    let tp = c.get("TotalProperty")?;
    if tp.get("comparison")?.str()? != "LessOrEqual" {
        return None;
    }
    Some((
        prop_of(tp.get("property")?.str()?)?,
        cap_of(tp.get("amount")?, triggered)?,
    ))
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

/// Whether the one constraint of target spec `t` is that its cards share an owner, in graveyards:
/// "from a single graveyard" (CR 400.3, 601.2c). Each later target of the word compares with the
/// first ([`share`]), which says it for all of them.
pub(in crate::lower) fn one_graveyard(t: &Value) -> bool {
    let only = |v: Option<&Value>, k: &str| match v.and_then(Value::arr) {
        Some([one]) => one.get(k).unwrap_or(one).str().map(str::to_owned),
        _ => None,
    };
    let zones = (t.get("kind").and_then(|k| k.get("Object"))).and_then(|o| o.get("zones"));
    only(t.get("constraints"), "CommonProperty").as_deref() == Some("Owners")
        && only(zones, "").as_deref() == Some("Graveyard")
}

/// Adds to target spec `t`, a later target of the word at slot `slot`, that its controller (a
/// card in a graveyard: its owner, CR 108.4a) is that of the first target of the word.
pub(in crate::lower) fn share(t: &mut Value, slot: usize) {
    let node = |k: &str, a: Value| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), a),
        ])
    };
    let first = Value::Obj(vec![
        ("slot".into(), Value::Int(slot as i64)),
        ("index".into(), Value::Int(0)),
    ]);
    let same = node(
        "ControlledBy",
        node("One", node("ControllerOf", node("Target", first))),
    );
    if let Value::Obj(fields) = t
        && let Some((_, v)) = fields.iter_mut().find(|(k, _)| k == "filter")
    {
        let own = core::mem::replace(v, Value::Null);
        *v = node("AllOf", Value::Arr(vec![own, same]));
    }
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
