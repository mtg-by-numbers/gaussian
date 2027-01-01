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

/// The slot of the first target of the word `objects` that was spread into one target each.
fn word_slot(objects: &Value) -> Option<i64> {
    args(objects).arr()?.first()?.get("args")?.int()
}

fn bf_filter(objects: &Value) -> Option<Value> {
    if kind(objects) == Some("Zone") {
        let a = args(objects);
        let scope = a.get("scope").and_then(|s| s.get("Shared"));
        return (scope.and_then(Value::str) == Some("Battlefield"))
            .then(|| a.get("filter").cloned().unwrap_or(Value::Null));
    }
    slot_filter(is_target_word(objects).then(|| word_slot(objects))??)
}

/// The filter of target slot `slot`, when its targets are permanents.
fn slot_filter(slot: i64) -> Option<Value> {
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

/// Whether a move's `objects` are a set of permanents on the battlefield, or
/// targets that are.
pub(crate) fn moves_permanents(objects: &Value) -> bool {
    bf_filter(objects).is_some()
}

/// Whether `objects` is one target, a permanent.
pub(crate) fn one_permanent(objects: &Value) -> bool {
    let x = args(objects);
    (kind(objects) == Some("One") && kind(x) == Some("Target"))
        .then(|| args(x).get("slot").and_then(Value::int))
        .flatten()
        .is_some_and(|slot| slot_filter(slot).is_some())
}

/// Whether `op` moves the targets of one slot, each a card in a zone that holds no permanent and no
/// spell (CR 108.2b, 400.7j): what they are does not change as they move.
pub(crate) fn moves_target_cards(op: &Value) -> bool {
    moves_target_cards_from(op, &["Graveyard", "Exile"])
}

/// Whether `op` moves the targets of one slot, each a card in one of the zones `from`.
pub(crate) fn moves_target_cards_from(op: &Value, from: &[&str]) -> bool {
    let objects = args(op).get("objects").filter(|_| kind(op) == Some("Move"));
    let slot = objects.and_then(|o| match kind(o) {
        Some("Targets") => args(o).int(),
        _ if is_target_word(o) => word_slot(o),
        _ => None,
    });
    TARGETS.with(|c| {
        c.borrow().iter().any(|s| {
            let of = s.get("kind").and_then(|k| k.get("Object"));
            let zones = of
                .and_then(|o| o.get("zones"))
                .and_then(Value::arr)
                .unwrap_or(&[]);
            slot.is_some()
                && s.get("slot").and_then(Value::int) == slot
                && of.and_then(|o| o.get("kind")).and_then(Value::str) == Some("Card")
                && !zones.is_empty()
                && zones
                    .iter()
                    .all(|z| z.str().is_some_and(|z| from.contains(&z)))
        })
    })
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
    let b = body_arm(ins, j, body)?;
    let p = match a.get("players").filter(|_| kind(inst) != Some("Optional")) {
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
