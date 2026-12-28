//! `gx-front::lower::ability::nest`: the effect index a keyword action reads of
//! its own earlier effects, in the body it lands in (CR 608.2c). The compile
//! numbers a body's top-level effects, and an effect inside a nested body takes
//! its enclosing top-level effect's number (`this_way.at`).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Effect, Refusal, Value, args, effects_of, field, kind};
use crate::lower::filter;
use crate::lower::flow;
use crate::lower::keyword_act;
use crate::lower::lanes::m1_t4::{field_mut, node};

thread_local! {
    /// The index of the top-level effect whose nested body is being lowered.
    static ENCLOSING: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// One `Operation`'s effects as they land at index `base` of a body (or of the
/// top-level effect `enclosing` holds): a keyword action's own reads of its
/// earlier effects name them in the body (CR 608.2c).
pub(super) fn effects_at(
    op: &Value,
    base: usize,
    enclosing: Option<usize>,
) -> Result<Vec<Effect>, Refusal> {
    // A clash's "if you win" effects are a nested body (CR 701.30d).
    if kind(op) == Some("Clash") {
        let prev = ENCLOSING.replace(enclosing.or(Some(base)));
        let r = crate::lower::clash::effect(args(op));
        ENCLOSING.set(prev);
        return r.map(|e| vec![e]);
    }
    if let Some(r) = crate::lower::enter::when::put(op, |op| effects_at(op, base, enclosing)) {
        return r;
    }
    if let Some(r) = crate::lower::library::exile_with_counters(op, enclosing.unwrap_or(base)) {
        return r;
    }
    if let Some(r) = crate::lower::token_entry::with_counters(op, base) {
        return r;
    }
    let mut list = effects_of(op)?;
    if kind(op) == Some("Keyword") {
        let at = |i: u8| enclosing.unwrap_or(base + usize::from(i));
        keyword_act::rebase(&mut list, &at)?;
    }
    Ok(list)
}

/// A conditional or a choice at index `at` of a body: what its nested bodies
/// read of their own effects is numbered by the top-level effect that holds
/// them (the compile's `this_way.at`).
pub(super) fn nested(
    inst: &Value,
    at: usize,
    enclosing: Option<usize>,
) -> Option<Result<Effect, Refusal>> {
    let prev = ENCLOSING.replace(enclosing.or(Some(at)));
    let r = flow::instruction(inst);
    ENCLOSING.set(prev);
    r
}

/// A move of one object "from your graveyard", or of "it, if it is still exiled"
/// ([`filter::one_still_in`]), as the conditional it says: if the target of a graveyard move, or
/// an object no set of moved ones names, is there, move it (CR 400.7, 608.2c, 614.6). `None` for
/// every other instruction.
pub(in crate::lower) fn if_still_there(inst: &Value) -> Option<Value> {
    let op = field(args(inst), "operation");
    let there = field(args(op), "objects");
    if kind(inst) != Some("Effect") || kind(op) != Some("Move") {
        return None;
    }
    let (one, at) = filter::one_still_in(there)?;
    // A move of the source itself out of exile, by its ability there, keeps its refusal.
    if kind(args(one)) == Some("Source") && at == "Exile" {
        return None;
    }
    let target = kind(args(one)) == Some("Target") && at == "Graveyard";
    if !target && (filter::set(there).is_ok() || filter::obj_ref(args(one)).is_err()) {
        return None;
    }
    let obj =
        |f: Vec<(&str, Value)>| Value::Obj(f.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    let run = |list| obj(vec![("instructions", Value::Arr(list))]);
    let mut then = inst.clone();
    let of = field_mut(field_mut(&mut then, "args")?, "operation")?;
    *field_mut(field_mut(of, "args")?, "objects")? = one.clone();
    let zone = obj(vec![("Shared", Value::Str(at.into()))]);
    let test = vec![
        ("object", args(one).clone()),
        ("filter", node("InZone", zone)),
    ];
    let whole = vec![
        ("condition", node("ObjectMatches", obj(test))),
        ("then", run(vec![then])),
        ("otherwise", run(Vec::new())),
    ];
    Some(node("If", obj(whole)))
}

/// The top-level effect index whose nested body is being lowered, if any.
pub(super) fn enclosing() -> Option<usize> {
    ENCLOSING.get()
}
