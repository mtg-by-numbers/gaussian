//! `gx-front::lower::lanes::piles_set`: "separate [a set of objects in any zone] into two
//! piles. [A player] chooses one of them. [Do this to] the chosen pile, [and that to] the
//! other" (CR 700.3, 700.3a, 700.3b).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `SeparatePiles(you separating, the set, a target player or one of your opponents choosing)`, then up to two of `Destroy(Selected)`, `Move(Selected -> exile)` and `Move(Unselected -> battlefield under you)` | `Library::SeparateSet { set, chooser, chosen, other }` |
//!
//! A chain is found in an ability's instruction lists at any depth by rewriting a copy (as
//! the library piles lane does): the instructions become one operation of this lane's own,
//! `GxPileSet`, which the `effect` hook lowers. A set the parser reads off an earlier
//! instruction's result (`Observed`, `Transition`) is not lowered; any other shape keeps its
//! refusals.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::piles::{effect_op, field, is_opponent, is_you, obj, walk_by};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::filter::{player_ref, set};
use crate::lower::{args, kind};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::library::{Library, PileFate, SeparateSet};

/// The parser kinds this lane lowers everywhere: none (the chain lowers only whole).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The synthetic operation a matched chain becomes.
const OP: &str = "GxPileSet";

/// The kinds a matched chain is exempted for.
const KINDS_OF: [&str; 4] = [
    "Operation::SeparatePiles",
    "ObjectSet::Selected",
    "ObjectSet::Unselected",
    "PlayerRef::OneOf",
];

/// Whether `v` is `Selected(r)` (`chosen`) or `Unselected(r)` (not).
fn pile_of(v: &Value, r: i64, chosen: bool) -> bool {
    kind(v) == Some(if chosen { "Selected" } else { "Unselected" }) && args(v).int() == Some(r)
}

/// `(is the chosen pile, its fate)` of an instruction acting on the piles of `r`.
fn fate(inst: &Value, r: i64) -> Option<(bool, PileFate)> {
    let (_, op, oa) = effect_op(inst)?;
    let objects = field(oa, "objects");
    let chosen = pile_of(objects, r, true);
    if !chosen && !pile_of(objects, r, false) {
        return None;
    }
    let dest = field(oa, "destination");
    let empty = |v: &Value| v.arr().is_some_and(<[_]>::is_empty);
    let fate = match op {
        "Destroy" if chosen && field(oa, "regeneration") == &Value::Bool(false) => {
            PileFate::Destroy
        }
        "Move"
            if empty(field(oa, "qualifiers"))
                && field(field(dest, "Exile"), "visibility").str() == Some("FaceUp") =>
        {
            PileFate::Exile
        }
        "Move" if empty(field(oa, "qualifiers")) && battlefield_yours(dest) => PileFate::Battlefield,
        _ => return None,
    };
    Some((chosen, fate))
}

/// Whether `dest` is the battlefield under your control, untapped, with no counters.
fn battlefield_yours(dest: &Value) -> bool {
    let b = field(dest, "Battlefield");
    let arrival = field(b, "arrival");
    is_you(field(field(b, "controller"), "Player"))
        && matches!(field(arrival, "controller"), Value::Null)
        && field(arrival, "tapped") == &Value::Bool(false)
        && empty_list(field(arrival, "counters"))
        && empty_list(field(arrival, "states"))
}

fn empty_list(v: &Value) -> bool {
    v.arr().is_some_and(<[_]>::is_empty)
}

/// The synthetic operation of the chain at `ins[at]`, and how many instructions it takes.
fn matched(ins: &[Value], at: usize) -> Option<(Value, usize)> {
    let (Some(r), "SeparatePiles", sa) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (chooser, objects) = (field(sa, "chooser"), field(sa, "objects"));
    // The set must be a plain set of the world, not another instruction's result.
    let plain = !matches!(
        kind(objects),
        Some("Observed" | "Transition" | "Selected" | "Unselected" | "InZone" | "Difference")
    );
    if !is_you(field(sa, "separator"))
        || !matches!(field(sa, "visibility"), Value::Null)
        || !plain
        || !(is_opponent(chooser) || kind(chooser) == Some("Target"))
    {
        return None;
    }
    let (mut chosen, mut other) = (None, None);
    let mut n = 1;
    while let Some((is_chosen, f)) = ins.get(at + n).and_then(|i| fate(i, r)) {
        let slot = if is_chosen { &mut chosen } else { &mut other };
        if slot.replace(f).is_some() {
            return None;
        }
        n += 1;
    }
    if n == 1 {
        return None;
    }
    let name = |f: Option<PileFate>| match f {
        Some(PileFate::Destroy) => Value::Str("Destroy".into()),
        Some(PileFate::Exile) => Value::Str("Exile".into()),
        Some(PileFate::Battlefield) => Value::Str("Battlefield".into()),
        None => Value::Null,
    };
    let who = if is_opponent(chooser) { Value::Null } else { chooser.clone() };
    let op = obj(vec![
        ("kind", Value::Str(OP.into())),
        (
            "args",
            obj(vec![
                ("objects", objects.clone()),
                ("chooser", who),
                ("chosen", name(chosen)),
                ("other", name(other)),
            ]),
        ),
    ]);
    let a = obj(vec![("result", Value::Int(0xffff_ffff)), ("operation", op)]);
    Some((obj(vec![("kind", Value::Str("Effect".into())), ("args", a)]), n))
}

/// An instruction array with its matched chains replaced; `None` when none matched.
fn rewrite(ins: &[Value]) -> Option<Vec<Value>> {
    let mut out = Vec::with_capacity(ins.len());
    let (mut found, mut i) = (false, 0);
    while i < ins.len() {
        if let Some((op, n)) = matched(ins, i) {
            out.push(op);
            found = true;
            i += n;
        } else {
            out.push(ins[i].clone());
            i += 1;
        }
    }
    found.then_some(out)
}

/// An ability holding the chain, lowered from a copy with the synthetic operation; `None` else.
fn ability(a: &Value) -> Answer<Ability> {
    Some(lower_ability(&walk_by(a, rewrite)?))
}

/// Whether kind `k` inside ability `a` is lowered by a chain this lane matched there.
fn exempt(a: &Value, k: &str) -> bool {
    KINDS_OF.contains(&k) && walk_by(a, rewrite).is_some()
}

fn fate_of(v: &Value) -> Option<PileFate> {
    match v.str()? {
        "Destroy" => Some(PileFate::Destroy),
        "Exile" => Some(PileFate::Exile),
        _ => Some(PileFate::Battlefield),
    }
}

/// The synthetic operation's `Library::SeparateSet`.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != OP {
        return None;
    }
    let chooser = field(a, "chooser");
    Some((|| {
        Ok(Effect::Library(Box::new(Library::SeparateSet(Box::new(SeparateSet {
            set: set(field(a, "objects"))?,
            chooser: if matches!(chooser, Value::Null) {
                None
            } else {
                Some(player_ref(chooser)?)
            },
            chosen: fate_of(field(a, "chosen")),
            other: fate_of(field(a, "other")),
        })))))
    })())
}
