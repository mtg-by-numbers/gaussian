//! `Transition { phase: Before }` reads of a moved set's controller, card types
//! and token status (CR 608.2h).

use std::cell::RefCell;

use crate::json::Value;
use crate::lower::lanes::m1_thisway::{EFFECT, Swap, atoms, body_arm, map_node, resolve, with};
use crate::lower::{Refusal, args, kind, shape};

pub(crate) const BEFORE: &str = "before";

std::thread_local! {
    static TARGETS: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

struct Guard(Vec<Value>);
impl Drop for Guard {
    fn drop(&mut self) {
        TARGETS.with(|c| c.replace(std::mem::take(&mut self.0)));
    }
}

pub(crate) fn with_targets<T>(a: &Value, f: impl FnOnce() -> T) -> T {
    let mut cur = a;
    while kind(cur) == Some("WithPresentation") {
        cur = args(cur).get("ability").unwrap_or(&Value::Null);
    }
    let ts = args(cur).get("announcement").and_then(|n| n.get("targets"));
    let _g = Guard(TARGETS.with(|c| c.replace(ts.and_then(Value::arr).unwrap_or(&[]).to_vec())));
    f()
}

pub(crate) fn is_target_word(v: &Value) -> bool {
    v.get("up_to_word").is_some()
}

fn bf_filter(objects: &Value) -> Option<Value> {
    if kind(objects) == Some("Zone") {
        let a = args(objects);
        let scope = a.get("scope").and_then(|s| s.get("Shared"));
        return (scope.and_then(Value::str) == Some("Battlefield"))
            .then(|| a.get("filter").cloned().unwrap_or(Value::Null));
    }
    let slot =
        is_target_word(objects).then(|| args(objects).arr()?.first()?.get("args")?.int())??;
    TARGETS.with(|c| {
        let ts = c.borrow();
        let spec = ts
            .iter()
            .find(|s| s.get("slot").and_then(Value::int) == Some(slot))?;
        let obj = spec.get("kind")?.get("Object")?;
        let zones = obj.get("zones").and_then(Value::arr)?;
        let ok = obj.get("kind").and_then(Value::str) == Some("Permanent")
            && zones.len() == 1
            && zones[0].str() == Some("Battlefield");
        ok.then(|| spec.get("filter").cloned().unwrap_or(Value::Null))
    })
}

/// Whether `objects` are one target that must be a creature on the battlefield: what the
/// text says "dies" of (CR 700.4).
pub(crate) fn one_creature_target(objects: &Value) -> bool {
    let word = args(objects);
    if kind(objects) != Some("One") || kind(word) != Some("Target") {
        return false;
    }
    let slot = args(word).get("slot").and_then(Value::int);
    TARGETS.with(|c| {
        c.borrow().iter().any(|s| {
            slot.is_some()
                && s.get("slot").and_then(Value::int) == slot
                && s.get("filter").is_some_and(|f| {
                    atoms(f)
                        .iter()
                        .any(|a| kind(a) == Some("CardType") && args(a).str() == Some("Creature"))
                })
        })
    })
}

/// Whether a move's `objects` are a set of permanents on the battlefield, or
/// targets that are.
pub(crate) fn moves_permanents(objects: &Value) -> bool {
    bf_filter(objects).is_some()
}

pub(crate) fn match_before(
    n: &Value,
    t: &Value,
    g: &Value,
    idx: i64,
    op_args: &Value,
) -> Result<Value, Refusal> {
    let err = || shape("matching this way");
    let filt = bf_filter(op_args.get("objects").unwrap_or(&Value::Null)).ok_or_else(err)?;
    let have = atoms(&filt);
    let rest: Vec<&Value> = atoms(g).into_iter().filter(|a| !have.contains(a)).collect();
    if rest.is_empty() {
        return Ok(with(t, EFFECT, Value::Int(idx)));
    }
    let before = args(t).get("phase").and_then(Value::str) == Some("Before");
    if !before || rest.len() > 3 || !rest.iter().all(|a| lki_atom(a)) {
        return Err(err());
    }
    // The one controller test is kept bare (`players::moved_by` reads it so).
    let filt = match rest.as_slice() {
        [one] => (*one).clone(),
        _ => Value::Obj(vec![
            ("kind".into(), Value::Str("AllOf".into())),
            (
                "args".into(),
                Value::Arr(rest.into_iter().cloned().collect()),
            ),
        ]),
    };
    let marked = with(&with(t, EFFECT, Value::Int(idx)), BEFORE, Value::Bool(true));
    Ok(with(
        n,
        "args",
        with(&with(args(n), "filter", filt), "objects", marked),
    ))
}

/// Whether `a` is a test the compiler reads of a moved member as it last
/// existed (CR 608.2h): its controller, a card type or its absence, or "nontoken"
/// (a token stays one when it leaves the battlefield, CR 111.7, 704.5d).
fn lki_atom(a: &Value) -> bool {
    match kind(a) {
        Some("ControlledBy" | "CardType") => true,
        Some("Not") => matches!(kind(args(a)), Some("CardType" | "Token")),
        _ => false,
    }
}

/// An `Optional` or `ForEachPlayer` at position `j` of `ins`, its body's
/// effects' references marked (CR 608.2c, 608.2d); a loop's player set is read
/// too, since it may name the move ("its controller", CR 608.2c).
pub(in crate::lower) fn optional(ins: &[Value], j: usize, inst: &Value) -> Swap<Value> {
    let a = args(inst);
    let body = a.get("body").unwrap_or(&Value::Null);
    let self_exile = kind(inst) == Some("Optional");
    let b = body_arm(ins, j, body, self_exile)?;
    let p = match a.get("players").filter(|_| !self_exile) {
        Some(p) => map_node(p, &mut |n| resolve(ins, j, n))?,
        None => None,
    };
    if b.is_none() && p.is_none() {
        return Ok(None);
    }
    let a = b.map_or_else(|| a.clone(), |b| with(a, "body", b));
    Ok(Some(with(
        inst,
        "args",
        p.map_or(a.clone(), |p| with(&a, "players", p)),
    )))
}
