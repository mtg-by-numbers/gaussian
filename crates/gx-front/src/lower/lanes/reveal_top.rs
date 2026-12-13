//! `gx-front::lower::lanes::reveal_top`: "reveal the top card of your library",
//! then act on it by what it is (CR 701.20a, 701.20b, 608.2c, 608.2h).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `Reveal { Take { count 1, from Top, Any card of one player's library } }` with result `r`, read later | `Library::RevealTop { player, n: 1 }` | 701.20a |
//! | `Matching { filter, Observed(r) }` | `ObjSet::MovedWhere(i, filter)`, `i` the reveal's effect index | 608.2c |
//! | `Observed(r)` as a `Move`'s objects | `ObjSet::Moved(i)` | 608.2c, 400.7 |
//! | `ObjectProperty { CurrentOrLastKnown, p, Query { index 0, Observed(r) } }` | `Expr::Sum(p, Moved(i))` (`arith`) | 608.2h, 202.3 |
//!
//! As `m1_thisway` does for a mill, the `ability` hook finds the reveal, lowers the
//! prefix before it to learn its effect index, and hands the shared lowering a copy
//! whose `Reveal` is a `RevealTop` and whose `Observed(r)` carry that index in a
//! `revealed` member, which the `set` hook reads. The move of the top card right
//! after the reveal is of the card revealed (CR 701.20b). A chain `library::look`
//! lowers, a second reveal, a reveal of more than one card, of a chosen name or
//! of a hand, and an `Observed(r)` anywhere else keep the refusals
//! `Operation::Reveal` and `ObjectSet::Observed` ([`exempt`] stays false).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{Swap, body_map_with, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::{ability as lower_ability, instructions};
use crate::lower::filter::{filter, player_set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, PlayerSet};
use gx_ir::library::Library;

/// The parser kinds this lane lowers: none globally ([`exempt`] decides per ability).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    set: Some(set),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The member a marked `Observed` carries: the reveal's effect index.
const REVEALED: &str = "revealed";
/// The operation kind a `Reveal` this lane takes is renamed to in the copy.
const OP: &str = "RevealTop";

/// An ability with a reveal this lane takes: lowered from a marked copy.
fn ability(a: &Value) -> Answer<Ability> {
    match copy(a) {
        Ok(Some(c)) => Some(lower_ability(&c)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The marked copy of ability `a`, `None` when it has no reveal this lane takes.
fn copy(a: &Value) -> Swap<Value> {
    body_map_with(a, &rewrite)
}

/// `RevealTop` of the player `a` names.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != OP {
        return None;
    }
    let who = a.get("players").unwrap_or(&Value::Null);
    Some(player_set(who).and_then(|p| match p {
        PlayerSet::One(player) => Ok(Effect::Library(Box::new(Library::RevealTop { player, n: 1 }))),
        _ => Err(shape("reveal top player")),
    }))
}

/// The cards of a marked reveal, with or without the test on them.
fn set(v: &Value) -> Answer<ObjSet> {
    match kind(v) {
        Some("Observed") if v.get(REVEALED).is_some() => Some(index(v).map(ObjSet::Moved)),
        Some("Matching") => {
            let o = args(v).get("objects").filter(|o| o.get(REVEALED).is_some())?;
            let f = args(v).get("filter").unwrap_or(&Value::Null);
            Some(index(o).and_then(|i| {
                // Wrong lowering (scenario mutant, CR 608.2c): the card's type test is dropped.
                let f = if crate::toggle::on("reveal-top-test-ignored") {
                    Filter::Any
                } else {
                    filter(f)?
                };
                Ok(ObjSet::MovedWhere(i, Box::new(f)))
            }))
        }
        _ => None,
    }
}

/// Whether ability `a` is one this lane lowers whole: its `Reveal` and every
/// `Observed` of it are taken, so none is left to refuse.
fn exempt(a: &Value, k: &str) -> bool {
    if !matches!(k, "Operation::Reveal" | "ObjectSet::Observed") {
        return false;
    }
    matches!(copy(a), Ok(Some(c)) if !left(&c))
}

/// Whether `v` holds a `Reveal` or an `Observed` this lane did not take.
fn left(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            matches!(kind(v), Some("Reveal"))
                || (kind(v) == Some("Observed") && v.get(REVEALED).is_none())
                || m.iter().any(|(_, x)| left(x))
        }
        Value::Arr(xs) => xs.iter().any(left),
        _ => false,
    }
}

/// The effect index a marked node carries.
fn index(v: &Value) -> Result<u8, Refusal> {
    v.get(REVEALED)
        .and_then(Value::int)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or_else(|| shape("reveal top source"))
}

/// The library's players when `inst` is `Reveal` of exactly the top card of one
/// player's library, and its result id.
fn top_card(inst: &Value) -> Option<(&Value, &Value, i64)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let op = args(inst).get("operation")?;
    let r = args(inst).get("result").and_then(Value::int)?;
    let take = op.get("args").filter(|_| kind(op) == Some("Reveal"))?.get("objects")?;
    let t = args(take);
    let one = t.get("count").is_some_and(|c| kind(c) == Some("Constant") && args(c).int() == Some(1));
    let zone = t.get("objects").filter(|z| kind(z) == Some("Zone"))?;
    let lib = args(zone).get("scope").and_then(|s| s.get("Players"))?;
    let any = args(zone).get("filter").is_some_and(|f| kind(f) == Some("Any"));
    (kind(take) == Some("Take")
        && one
        && t.get("from").and_then(Value::str) == Some("Top")
        && any
        && lib.get("zone").and_then(Value::str) == Some("Library")
        && (0..0xFFFF_FF00).contains(&r))
    .then(|| (lib.get("players").unwrap_or(&Value::Null), args(op).get("objects").unwrap_or(&Value::Null), r))
}

/// The body's instructions with its one reveal renamed and its readers marked;
/// `lead` effects come before the body's own.
fn rewrite(ins: &[Value], lead: usize) -> Swap<Vec<Value>> {
    let Some(j) = ins.iter().position(|x| top_card(x).is_some()) else {
        return Ok(None);
    };
    let Some((who, take, r)) = top_card(&ins[j]) else {
        return Ok(None);
    };
    // A second reveal, or a chain `library::look` lowers, is not this lane's.
    let reveals = |x: &Value| kind(args(x).get("operation").unwrap_or(&Value::Null)) == Some("Reveal");
    if ins.iter().enumerate().any(|(i, x)| i != j && reveals(x))
        || crate::lower::library::look::lower_at(ins, j, &[]).is_some_and(|(_, e)| e.is_ok())
    {
        return Ok(None);
    }
    let at = i64::try_from(instructions(&ins[..j])?.len() + lead).map_err(|_| shape("reveal top source"))?;
    let mut out = ins.to_vec();
    for (k, x) in ins.iter().enumerate().skip(j + 1) {
        // The move right after the reveal takes the top card again: the card
        // revealed (CR 701.20b).
        let again = (k == j + 1).then_some(take);
        match mark(x, (r, at, again)) {
            Ok(Some(new)) => out[k] = new,
            Ok(None) => {}
            Err(()) => return Ok(None),
        }
    }
    crate::fields::consume(
        args(&ins[j]).get("operation").unwrap_or(&Value::Null),
        "CR 701.20a: the reveal is the top card of one library, renamed",
    );
    let renamed = obj(&[("kind", Value::Str(OP.into())), ("args", obj(&[("players", who.clone())]))]);
    out[j] = with(&ins[j], "args", with(args(&ins[j]), "operation", renamed));
    Ok(Some(out))
}

/// An object value of `members`.
fn obj(members: &[(&str, Value)]) -> Value {
    Value::Obj(members.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect())
}

/// Whether `v` is `Observed(r)`.
fn is_observed(v: &Value, r: i64) -> bool {
    kind(v) == Some("Observed") && args(v).int() == Some(r)
}

/// `v` with each `Observed(r)` (and a `Take` that is `again`) marked with index
/// `at`: the objects of a `Matching`, a `Query` or a `Move`. `Err` for an
/// `Observed(r)` anywhere else.
fn mark(v: &Value, c: (i64, i64, Option<&Value>)) -> Result<Option<Value>, ()> {
    let (r, at, again) = c;
    match v {
        Value::Obj(m) => {
            if is_observed(v, r) {
                return Err(());
            }
            if matches!(kind(v), Some("Matching" | "Query" | "Move"))
                && let Some(o) = args(v).get("objects")
                && (is_observed(o, r) || again == Some(o) && kind(v) == Some("Move"))
            {
                crate::fields::read(o);
                let top = obj(&[("kind", Value::Str("Observed".into())), ("args", Value::Int(r))]);
                let marked = with(&top, REVEALED, Value::Int(at));
                return Ok(Some(with(v, "args", with(args(v), "objects", marked))));
            }
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (_, x)) in m.iter().enumerate() {
                if let Some(new) = mark(x, c)? {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            Ok(out.map(Value::Obj))
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = mark(x, c)? {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            Ok(out.map(Value::Arr))
        }
        _ => Ok(None),
    }
}
