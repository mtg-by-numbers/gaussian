//! `gx-front::lower::lanes::m1p_reveal`: the M1P-3 lane's lowering: reveal
//! until a card passes a filter, the revealed rest to the graveyard, and
//! discover (CR 701.20a, 701.57a, 118.9).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `RevealUntil { count 1, at_most null, filter, library }` then `Move { Observed(that result) in the library -> OwnersGraveyard }` (a plain move), anywhere in a body | `Library::RevealUntilRest { player: library, filter, to: graveyard, rest: Graveyard, cast_free: None, into: 0 }` | 701.20a |
//! | `Keyword { action: Discover { amount: Constant(N) }, actor: One(AbilityController) }` | `Library::RevealUntilRest { player: You, filter: not a land and mana value at most N, to: hand, rest: Bottom, cast_free: Some(N), into: 0 }` | 701.57a, 118.9 |
//! | `Recorded(k)` after a discover whose result is `k` in the same body | `ObjSet::Found(k)` | 701.57a, 608.2h |
//!
//! | `ExileLibraryUntil`, whatever follows it | `library/until`'s | 406.1, 608.2c |
//! | the same search with any other place for the found card or for the rest | `library/until`'s | 701.20a, 401.4 |
//!
//! All rewrite in the `ability` hook: it finds the shape anywhere in the
//! ability (nested bodies too), replaces it in a copy by one lane-private
//! `Effect` whose operation is `M1pRevealUntilRest` or `M1pDiscover`, and
//! lowers the copy with the shared lowering; the `effect` hook then lowers
//! those two kinds. Any other arrangement of the chain's own kinds keeps its
//! refusal by name. A discover with any other actor or an
//! amount that is not a constant refuses `shape:discover actor` or
//! `shape:discover amount`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::with;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{filter, number, player_ref};
use crate::lower::library::until;
use crate::lower::{Refusal, args, empty, kind, null, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, Prop};
use gx_ir::library::{Dest, Library, Rest};
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["KeywordAction::Discover"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    set: Some(found_set),
    number: Some(until::number),
    ..Hooks::NONE
};

/// The lane-private operation kind of a matched reveal-until chain.
const UNTIL: &str = "M1pRevealUntilRest";
/// The lane-private operation kind of a discover.
const DISCOVER: &str = "M1pDiscover";
/// The lane-private object set of a discover's found card.
pub(crate) const FOUND: &str = "M1pFound";
/// The value of a member, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An object from its members.
pub(crate) fn obj(m: &[(&str, Value)]) -> Value {
    Value::Obj(
        m.iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect(),
    )
}

/// An `Effect` instruction's result and operation (kind, arguments).
fn effect_op(inst: &Value) -> Option<(&Value, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((field(a, "result"), kind(op)?, args(op)))
}

/// Whether `inst` is a discover keyword action.
fn is_discover(inst: &Value) -> bool {
    matches!(effect_op(inst), Some((_, "Keyword", a)) if field(a, "action").get("Discover").is_some())
}

/// A reveal-until of one card and the move of its revealed cards (the found
/// one among them) to their owners' graveyards, at `ins[at]`: the chain's
/// `(result, library, filter)`.
fn chain(ins: &[Value], at: usize) -> Option<(&Value, &Value, &Value)> {
    let (res, "RevealUntil", ra) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let one = field(ra, "count");
    if kind(one) != Some("Constant") || args(one).int() != Some(1) || !null(ra.get("at_most")) {
        return None;
    }
    let (_, "Move", ma) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let from = field(ma, "objects");
    let seen = field(args(from), "objects");
    let grave = field(ma, "destination").get("OwnersGraveyard")?;
    let plain = empty(grave.get("counters")) && empty(grave.get("states"));
    let observed = kind(seen) == Some("Observed") && args(seen).int() == res.int();
    let library = field(args(from), "zone").str() == Some("Library");
    let later_reads = res
        .int()
        .is_some_and(|r| ins[at + 2..].iter().any(|x| reads_observed(x, r)));
    (empty(ma.get("qualifiers"))
        && plain
        && kind(from) == Some("InZone")
        && observed
        && library
        && !later_reads)
        .then(|| (res, field(ra, "library"), field(ra, "filter")))
}

/// Whether `v` holds `Observed(r)` anywhere.
fn reads_observed(v: &Value, r: i64) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("Observed") && args(v).int() == Some(r))
                || m.iter().any(|(_, x)| reads_observed(x, r))
        }
        Value::Arr(xs) => xs.iter().any(|x| reads_observed(x, r)),
        _ => false,
    }
}

/// `v` with each `Recorded(k)` of a result in `ks` replaced by the
/// lane-private found set; `None` when none is.
fn found_refs(v: &Value, ks: &[i64]) -> Option<Value> {
    match v {
        Value::Obj(m) => {
            if kind(v) == Some("Recorded") && args(v).int().is_some_and(|k| ks.contains(&k)) {
                return Some(with(v, "kind", Value::Str(FOUND.into())));
            }
            let mut out = Vec::with_capacity(m.len());
            let mut changed = false;
            for (k, x) in m {
                let new = found_refs(x, ks);
                changed |= new.is_some();
                out.push((k.clone(), new.unwrap_or_else(|| x.clone())));
            }
            changed.then_some(Value::Obj(out))
        }
        Value::Arr(xs) => {
            let new: Vec<Option<Value>> = xs.iter().map(|x| found_refs(x, ks)).collect();
            new.iter().any(Option::is_some).then(|| {
                Value::Arr(
                    xs.iter()
                        .zip(new)
                        .map(|(x, n)| n.unwrap_or_else(|| x.clone()))
                        .collect(),
                )
            })
        }
        _ => None,
    }
}

/// `v` with every chain and discover replaced by its lane-private effect;
/// `None` when there is none.
fn rewrite(v: &Value) -> Option<Value> {
    match v {
        Value::Obj(m) => {
            if is_discover(v) {
                let a = args(v);
                let op = field(a, "operation");
                let new = obj(&[
                    ("kind", Value::Str(DISCOVER.into())),
                    ("args", args(op).clone()),
                ]);
                return Some(with(v, "args", with(a, "operation", new)));
            }
            let mut out = Vec::with_capacity(m.len());
            let mut changed = false;
            for (k, x) in m {
                let new = match x.arr() {
                    Some(ins) if k == "instructions" => rewrite_body(ins),
                    _ => rewrite(x),
                };
                changed |= new.is_some();
                out.push((k.clone(), new.unwrap_or_else(|| x.clone())));
            }
            changed.then_some(Value::Obj(out))
        }
        Value::Arr(xs) => rewrite_all(xs).map(Value::Arr),
        _ => None,
    }
}

/// `xs` with each member rewritten; `None` when none changed.
fn rewrite_all(xs: &[Value]) -> Option<Vec<Value>> {
    let new: Vec<Option<Value>> = xs.iter().map(rewrite).collect();
    new.iter().any(Option::is_some).then(|| {
        xs.iter()
            .zip(new)
            .map(|(x, n)| n.unwrap_or_else(|| x.clone()))
            .collect()
    })
}

/// The `Effect` of a matched chain with result `res`: [`UNTIL`] of `members`.
fn until_effect(res: &Value, members: &[(&str, Value)]) -> Value {
    let op = obj(&[("kind", Value::Str(UNTIL.into())), ("args", obj(members))]);
    obj(&[
        ("kind", Value::Str("Effect".into())),
        ("args", obj(&[("result", res.clone()), ("operation", op)])),
    ])
}

/// The instructions from `ins[at]` on, where a chain [`until`] reads starts:
/// its effect, then the rest rewritten.
fn parts(ins: &[Value], at: usize, c: until::Chain) -> Vec<Value> {
    let after = &ins[at + c.used..];
    let mut out = vec![c.effect];
    // CR 608.2h: a later read of the found card's mana value.
    let later = c.found.map(|r| {
        after
            .iter()
            .map(|x| until::mana_reads(x, r).unwrap_or_else(|| x.clone()))
            .collect::<Vec<_>>()
    });
    let after = later.as_deref().unwrap_or(after);
    match rewrite_body(after) {
        Some(Value::Arr(xs)) => out.extend(xs),
        _ => out.extend(after.iter().cloned()),
    }
    out
}

/// An `instructions` array with each chain folded to one effect and every
/// other instruction rewritten; `None` when nothing changed.
fn rewrite_body(ins: &[Value]) -> Option<Value> {
    let mut out = Vec::with_capacity(ins.len());
    let mut changed = false;
    let mut found: Vec<i64> = Vec::new();
    let mut i = 0;
    while i < ins.len() {
        if let Some(c) = until::chain(ins, i) {
            out.extend(parts(ins, i, c));
            return Some(Value::Arr(out));
        }
        if let Some((res, library, flt)) = chain(ins, i) {
            out.push(until_effect(
                res,
                &[("library", library.clone()), ("filter", flt.clone())],
            ));
            changed = true;
            i += 2;
            continue;
        }
        // CR 701.57a, 608.2h: a later read of the discovered card.
        let seen = found_refs(&ins[i], &found);
        let here = seen.as_ref().unwrap_or(&ins[i]);
        if is_discover(here)
            && let Some(k) = field(args(here), "result").int()
        {
            found.push(k);
        }
        match rewrite(here).or(seen) {
            Some(n) => {
                changed = true;
                out.push(n);
            }
            None => out.push(ins[i].clone()),
        }
        i += 1;
    }
    changed.then_some(Value::Arr(out))
}

/// An ability holding a chain or a discover: lowered from a copy with each
/// replaced by its lane-private effect; `None` for any other.
fn ability(a: &Value) -> Answer<Ability> {
    rewrite(a).map(|copy| super::m1_thisway::lowered_copy(a, &copy))
}

/// The lane-private found set (CR 701.57a, 608.2h).
fn found_set(v: &Value) -> Answer<ObjSet> {
    if kind(v) != Some(FOUND) {
        return None;
    }
    Some(match args(v).int().and_then(|k| u8::try_from(k).ok()) {
        Some(k) => Ok(ObjSet::Found(k)),
        None => Err(shape("found card")),
    })
}

/// The lane-private operations.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    match k {
        UNTIL => Some(until_grave(a)),
        DISCOVER => Some(discover(a)),
        until::KIND => Some(until::lower(a)),
        _ => None,
    }
}

/// A reveal-until of one card with the revealed cards to the graveyard (CR 701.20a).
fn until_grave(a: &Value) -> Result<Effect, Refusal> {
    Ok(Effect::Library(Box::new(Library::RevealUntilRest {
        player: player_ref(field(a, "library"))?,
        filter: filter(field(a, "filter"))?,
        to: Dest::Zone(Destination::Graveyard),
        rest: Rest::Graveyard,
        cast_free: None,
        into: 0,
    })))
}

/// Discover N by you (CR 701.57a): reveal until a card that is not a land and
/// has mana value at most N, cast it free or put it into hand, the rest on the
/// bottom in a random order.
fn discover(a: &Value) -> Result<Effect, Refusal> {
    let you = field(a, "actor");
    if kind(you) != Some("One") || kind(args(you)) != Some("AbilityController") {
        return Err(shape("discover actor"));
    }
    let amount = field(field(a, "action"), "Discover");
    // CR 608.2h: one number, read once, for the search and for the cast; a
    // computed one below 0 counts as 0 (CR 107.1b) where it is compiled.
    let Ok(n) = number(field(amount, "amount")) else {
        return Err(shape("discover amount"));
    };
    if matches!(n, Num::Fixed(v) if v < 0) {
        return Err(shape("discover amount"));
    }
    let found = Filter::AllOf(vec![
        Filter::Not(Box::new(Filter::Type(CardType::Land))),
        Filter::Compare(Prop::ManaValue, Cmp::Le, n.clone()),
    ]);
    Ok(Effect::Library(Box::new(Library::RevealUntilRest {
        player: gx_ir::filter::PlayerRef::You,
        filter: found,
        to: Dest::Zone(Destination::Hand),
        rest: Rest::Bottom,
        cast_free: Some(n),
        into: 0,
    })))
}
