//! `gx-front::lower::enter::when`: what a permanent enters with or as only when it is of some kind
//! (CR 614.1c, 614.1d, 614.12), an arrival's `BattlefieldState::When`.
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | a `Move` onto the battlefield whose arrival has only `When { entry, filter }` states | the put without them, then one [`Effect::EntersWhen`] for each |
//! | a `Move` onto the battlefield whose arrival has one `Optional` state | [`Effect::MayElse`] of the put with it and the put without |
//! | a `ChooseObjects` and the `Move` of what it chose, so written, with or without a number bound between | the number, the choice and put without them, then the same |
//!
//! The filter is asked of the permanent as it enters, never of the card where it was. The entry that also
//! attacks asks "if that card is" so of the one card chosen, and is read as that test and two puts
//! ([`by_card`]). Any other that says more than counters and "tapped" refuses `shape:arrival when`. As
//! the release has the same form for "if it's" and "if that card is", a look at cards that
//! puts one of them there so is not read, and the compiler refuses a test of the mana value.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::lanes::m1_thisway::with;
use crate::lower::{Refusal, args, counter, filter, kind, shape};
use gx_ir::effect::Effect;
use gx_ir::enter::EntersWhen;

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The states of the arrival of destination `d` when each is a `When`.
fn states(d: &Value) -> Option<Vec<&Value>> {
    let all = at(at(d.get("Battlefield")?, "arrival"), "states").arr()?;
    let whens: Vec<_> = all.iter().filter_map(|s| s.get("When")).collect();
    (!all.is_empty() && whens.len() == all.len()).then_some(whens)
}

/// Destination `d` without the states of its arrival.
fn bare(d: &Value) -> Value {
    let b = at(d, "Battlefield");
    let arrival = with(at(b, "arrival"), "states", Value::Arr(Vec::new()));
    with(d, "Battlefield", with(b, "arrival", arrival))
}

/// Node `v` with its argument `k` replaced by `new`.
fn arg(v: &Value, k: &str, new: Value) -> Value {
    with(v, "args", with(args(v), k, new))
}

/// One `When` as the effect behind the put.
fn effect(when: &Value) -> Result<Effect, Refusal> {
    let refuse = || shape("arrival when");
    let entry = at(when, "entry");
    let known = |k: &str| matches!(k, "counters" | "tapped" | "states");
    if (entry.obj().into_iter().flatten()).any(|(k, v)| !known(k) && crate::fields::is_present(v)) {
        return Err(refuse());
    }
    let tapped = matches!(entry.get("tapped"), Some(Value::Bool(true)));
    let mut counters = Vec::new();
    for c in at(entry, "counters").arr().unwrap_or(&[]) {
        let Some([k, n]) = c.arr() else {
            return Err(refuse());
        };
        counters.push((counter::object_kind(k)?, filter::number(n)?));
    }
    match at(entry, "states").arr() {
        None | Some([]) => {}
        _ => return Err(refuse()),
    }
    if !tapped && counters.is_empty() {
        return Err(refuse());
    }
    Ok(Effect::EntersWhen(Box::new(EntersWhen {
        test: filter::filter(at(when, "filter"))?,
        tapped,
        counters,
    })))
}

/// `out`, the one put of a move, and behind it what `whens` say of the permanent it makes.
fn behind(mut out: Vec<Effect>, whens: &[&Value]) -> Result<Vec<Effect>, Refusal> {
    if out.len() != 1 {
        return Err(shape("arrival when"));
    }
    for w in whens {
        out.push(effect(w)?);
    }
    Ok(out)
}

/// How the permanent may enter instead, by the choice of the ability's controller ("face up or face down"), when
/// that is all the arrival of destination `d` says.
fn optional(d: &Value) -> Option<&Value> {
    let Some([s]) = at(at(d.get("Battlefield")?, "arrival"), "states").arr() else {
        return None;
    };
    let o = s.get("Optional")?;
    (kind(at(o, "decider")) == Some("AbilityController")).then(|| at(o, "entry"))
}

/// The put of `op` with the arrival `entry` when its controller says yes, else without it (CR 608.2d).
fn either(
    op: &Value,
    d: &Value,
    entry: &Value,
    lower: impl Fn(&Value) -> Result<Vec<Effect>, Refusal>,
) -> Result<Vec<Effect>, Refusal> {
    let b = at(d, "Battlefield");
    let arrival = at(b, "arrival");
    // The arrival itself and the other way to enter say nothing but states.
    let says = |v: &Value| crate::fields::is_present(v) && !matches!(v, Value::Bool(false));
    let more = |v: &Value| (v.obj().into_iter().flatten()).any(|(k, v)| k != "states" && says(v));
    if more(arrival) || more(entry) {
        return Err(shape("arrival"));
    }
    let since = crate::fields::mark();
    let put = |arrival: Value| {
        let d = with(d, "Battlefield", with(b, "arrival", arrival));
        let op_now = arg(op, "destination", d);
        let out = lower(&op_now);
        crate::fields::read_rewritten(since, op, &op_now);
        out
    };
    let states = with(arrival, "states", at(entry, "states").clone());
    Ok(vec![Effect::MayElse(Box::new([
        put(states)?,
        put(with(arrival, "states", Value::Arr(Vec::new())))?,
    ]))])
}

/// The operation `op` when it is such a `Move`, `lower` being the lowering of a plain one; `None` for any
/// other.
pub(in crate::lower) fn put(
    op: &Value,
    lower: impl Fn(&Value) -> Result<Vec<Effect>, Refusal>,
) -> Option<Result<Vec<Effect>, Refusal>> {
    if kind(op) != Some("Move") {
        return None;
    }
    let d = at(args(op), "destination");
    if let Some(entry) = optional(d) {
        return Some(either(op, d, entry, lower));
    }
    let whens = states(d)?;
    let plain = arg(op, "destination", bare(d));
    let since = crate::fields::mark();
    Some(lower(&plain).and_then(|out| {
        crate::fields::read_rewritten(since, op, &plain);
        behind(out, &whens)
    }))
}

/// Instruction `inst`'s operation, of kind `k`.
fn operation<'a>(inst: &'a Value, k: &str) -> Option<&'a Value> {
    let op = at(args(inst), "operation");
    (kind(inst) == Some("Effect") && kind(op) == Some(k)).then_some(op)
}

/// `inst` with destination `d` of its move, or of what may be chosen for it, without its states.
fn plain(inst: &Value, d: &Value) -> Value {
    let op = at(args(inst), "operation");
    let moved = |c: &Value| {
        c.get("CanMoveTo")
            .is_some_and(|m| at(m, "destination") == d)
    };
    let op = match at(args(op), "constraints").arr() {
        _ if at(args(op), "destination") == d => arg(op, "destination", bare(d)),
        // CR 608.2d: only what can be put there may be chosen.
        Some([c]) if moved(c) => {
            let m = with(at(c, "CanMoveTo"), "destination", bare(d));
            arg(op, "constraints", Value::Arr(vec![with(c, "CanMoveTo", m)]))
        }
        _ => return inst.clone(),
    };
    arg(inst, "operation", op)
}

/// A card put onto the battlefield that attacks only if it is of a kind, where one card was chosen: the
/// move `put` as a test of the card where it is and one of two moves (CR 508.4, 608.2c). `None` when no `When`
/// attacks, or there are several, or more than one card may be chosen by `pick`.
pub(in crate::lower) fn by_card(pick: &Value, put: &Value) -> Option<Value> {
    let mv = args(at(args(put), "operation"));
    let (set, d) = (at(mv, "objects"), at(mv, "destination"));
    let whens = states(d)?;
    let [when] = whens[..] else { return None };
    let entry = at(when, "entry");
    let [s] = at(entry, "states").arr()? else {
        return None;
    };
    let count = at(args(at(args(pick), "operation")), "count");
    let one = ["AsManyAsCan", "UpTo", "Exactly"].iter().any(|k| {
        (count.get(k)).is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1))
    });
    let b = at(d, "Battlefield");
    let arrival = at(b, "arrival");
    let bare_put = !crate::fields::is_present(at(arrival, "counters"))
        && !matches!(arrival.get("tapped"), Some(Value::Bool(true)));
    let more = crate::fields::is_present(at(entry, "counters"));
    if !one || !bare_put || more || s.get("Attacking").is_none() {
        return None;
    }
    let node = |k: &str, a: Value| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), a),
        ])
    };
    let obj = |fields: Vec<(&str, Value)>| {
        Value::Obj(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
    };
    let moved = |arrival: Value| {
        let d = with(d, "Battlefield", with(b, "arrival", arrival));
        let op = arg(at(args(put), "operation"), "destination", d);
        obj(vec![(
            "instructions",
            Value::Arr(vec![arg(put, "operation", op)]),
        )])
    };
    let yes = with(
        &with(arrival, "states", at(entry, "states").clone()),
        "tapped",
        at(entry, "tapped").clone(),
    );
    let no = with(arrival, "states", Value::Arr(Vec::new()));
    // Wrong lowering (scenario mutant, CR 508.4): it never enters attacking.
    let never = crate::toggle::on("when-attacking-never-so");
    let its = obj(vec![
        ("filter", at(when, "filter").clone()),
        ("objects", set.clone()),
    ]);
    let test = node(
        "Compare",
        obj(vec![
            ("comparison", Value::Str("GreaterOrEqual".into())),
            ("value", node("Constant", Value::Int(1))),
        ]),
    );
    let is_one = obj(vec![
        ("left", node("CountObjects", node("Matching", its))),
        ("test", test),
    ]);
    Some(node(
        "If",
        obj(vec![
            ("condition", node("Compare", is_one)),
            ("then", moved(if never { no.clone() } else { yes })),
            ("otherwise", moved(no)),
        ]),
    ))
}

/// A choice at `ins[i]` and the put of what was chosen: the instructions used and the effects. `None`
/// when no such put follows.
pub(in crate::lower) fn chosen(
    ins: &[Value],
    i: usize,
) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let pick = ins.get(i)?;
    operation(pick, "ChooseObjects")?;
    let result = args(pick).get("result").and_then(Value::int)?;
    let numbers = (ins.iter().skip(i + 1)).take_while(|x| operation(x, "BindValue").is_some());
    let at_put = i + 1 + numbers.count();
    let put = ins.get(at_put)?;
    let mv = operation(put, "Move")?;
    let set = at(args(mv), "objects");
    if kind(set) != Some("Selected") || args(set).int() != Some(result) {
        return None;
    }
    let d = at(args(mv), "destination");
    let whens = states(d)?;
    let lower = || {
        // A number bound after the choice reads nothing the choice changes (CR 608.2c).
        let mut out = Vec::new();
        for b in &ins[i + 1..at_put] {
            out.push(crate::lower::arith::bind_value(args(b))?);
        }
        let bare = [plain(pick, d), plain(put, d)];
        let since = crate::fields::mark();
        out.extend(behind(instructions(&bare)?, &whens)?);
        crate::fields::read_rewritten(since, pick, &bare[0]);
        crate::fields::read_rewritten(since, put, &bare[1]);
        Ok(out)
    };
    Some((at_put + 1 - i, lower()))
}
