//! A choice of any number of untapped creatures whose filter names no
//! controller (CR 608.2d, 109.5). In one card the pinned grammar release reads
//! "any number of untapped creatures you control" without "you control": the
//! choice would offer the opponent's creatures too (#4441). For the Oracle ids in
//! [`MISREAD`] the filter gets the controller conjunct on the decoded abilities,
//! before they are lowered. A face of the list whose data no longer has the shape
//! is left alone (the entry can go: `tests/tapown.rs` says so); one that has it
//! other than once, or under a filter that is not a conjunction, is refused. Every
//! other reading without a controller keeps its refusal (`shape:tap any controller`).
//! The `pool_has_no_unlisted_tap_choice` test lists every pool card with the shape
//! whose text says "you control" and that is not named.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use crate::ogram::FaceRec;

/// Oracle ids whose pinned reading leaves the controller out of the choice (#4441).
pub const MISREAD: &[&str] = &["f758bad0-8f36-4985-ad1d-66b695f3bbb6"];

/// Whether any node of `v` is a `ControlledBy`.
fn controlled(v: &Value) -> bool {
    if kind(v) == Some("ControlledBy") {
        return true;
    }
    match v {
        Value::Arr(xs) => xs.iter().any(controlled),
        Value::Obj(kv) => kv.iter().any(|(_, x)| controlled(x)),
        _ => false,
    }
}

/// The operation of an `Effect` instruction and its result index.
fn effect(ins: &Value) -> Option<(&Value, i64)> {
    if kind(ins) != Some("Effect") {
        return None;
    }
    let a = args(ins);
    Some((a.get("operation")?, a.get("result")?.int()?))
}

/// Whether `op` is a `ChooseObjects` of any number of battlefield permanents
/// for the ability's controller whose filter names no controller.
fn bare_choice(op: &Value) -> bool {
    if kind(op) != Some("ChooseObjects") {
        return false;
    }
    let a = args(op);
    let any = a.get("count").and_then(Value::str) == Some("AnyNumber");
    let you = a
        .get("player")
        .is_some_and(|p| kind(p) == Some("AbilityController"));
    let set = a.get("objects").filter(|s| kind(s) == Some("Zone"));
    let open = set
        .and_then(|s| args(s).get("filter"))
        .is_some_and(|f| !controlled(f));
    any && you && open
}

/// Whether `xs[i]` is such a choice and `xs[i + 1]` taps what it chose.
fn pair(xs: &[Value], i: usize) -> bool {
    let (Some((op, r)), Some(next)) = (xs.get(i).and_then(effect), xs.get(i + 1)) else {
        return false;
    };
    let Some((tap, _)) = effect(next) else {
        return false;
    };
    let a = args(tap);
    let sel = a.get("objects").filter(|o| kind(o) == Some("Selected"));
    bare_choice(op)
        && kind(tap) == Some("SetTapped")
        && a.get("tapped") == Some(&Value::Bool(true))
        && sel.and_then(|o| args(o).int()) == Some(r)
}

/// The number of tapping choices under `v` with the shape.
fn count(v: &Value) -> usize {
    match v {
        Value::Arr(xs) => {
            (0..xs.len()).filter(|&i| pair(xs, i)).count() + xs.iter().map(count).sum::<usize>()
        }
        Value::Obj(kv) => kv.iter().map(|(_, x)| count(x)).sum(),
        _ => 0,
    }
}

/// Whether any instructions of `v` hold a tapping choice with the shape.
pub fn has_shape(v: &Value) -> bool {
    count(v) > 0
}

fn member<'a>(v: &'a mut Value, k: &str) -> Option<&'a mut Value> {
    let Value::Obj(kv) = v else { return None };
    kv.iter_mut().find(|(n, _)| n == k).map(|(_, x)| x)
}

/// Adds "you control" to the filter of the choice `op`; false when the filter
/// is not a conjunction.
fn add_controller(op: &mut Value) -> bool {
    let Some(f) = member(op, "args")
        .and_then(|a| member(a, "operation"))
        .and_then(|a| member(a, "args"))
        .and_then(|a| member(a, "objects"))
        .and_then(|s| member(s, "args"))
        .and_then(|s| member(s, "filter"))
    else {
        return false;
    };
    if kind(f) != Some("AllOf") {
        return false;
    }
    let t = |s: &str, x| (s.to_string(), x);
    let you = Value::Obj(vec![
        t("kind", Value::Str("ControlledBy".into())),
        t(
            "args",
            Value::Obj(vec![
                t("kind", Value::Str("One".into())),
                t(
                    "args",
                    Value::Obj(vec![t("kind", Value::Str("AbilityController".into()))]),
                ),
            ]),
        ),
    ]);
    match member(f, "args") {
        Some(Value::Arr(xs)) => {
            xs.push(you);
            true
        }
        _ => false,
    }
}

fn correct(v: &mut Value) -> bool {
    match v {
        Value::Arr(xs) => {
            let at: Vec<_> = (0..xs.len()).filter(|&i| pair(xs, i)).collect();
            at.into_iter().all(|i| add_controller(&mut xs[i])) && xs.iter_mut().all(correct)
        }
        Value::Obj(kv) => kv.iter_mut().all(|(_, x)| correct(x)),
        _ => true,
    }
}

/// The face with its choice's controller added, when it is named and has the
/// shape; `None` when nothing is to be corrected. A named face with the shape
/// other than once, or not correctable, is refused.
pub fn fix(f: &FaceRec) -> Result<Option<FaceRec>, Refusal> {
    // The wrong engine of `TapChoiceDropsController`: no controller is added.
    if !MISREAD.contains(&f.oracle_id.as_str()) || crate::toggle::on("tap-choice-drops-controller")
    {
        return Ok(None);
    }
    let Some(abs) = f.card.get("abilities").filter(|a| has_shape(a)) else {
        return Ok(None);
    };
    if count(abs) != 1 {
        return Err(shape("tap any controller"));
    }
    let mut card = f.card.clone();
    let done = match &mut card {
        Value::Obj(kv) => kv
            .iter_mut()
            .filter(|(k, _)| k == "abilities")
            .all(|(_, a)| correct(a)),
        _ => false,
    };
    if !done || card.get("abilities").is_some_and(has_shape) {
        return Err(shape("tap any controller"));
    }
    Ok(Some(FaceRec {
        oracle_id: f.oracle_id.clone(),
        face_index: f.face_index,
        layout: f.layout.clone(),
        pool: f.pool,
        status: f.status.clone(),
        readings: f.readings,
        card,
        printed_pt: f.printed_pt.clone(),
        name: f.name.clone(),
    }))
}
