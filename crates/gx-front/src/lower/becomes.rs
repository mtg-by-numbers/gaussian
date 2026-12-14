//! "Becomes a <creature type>" sets the creature types (CR 205.1a, 613.1d). In
//! three cards the pinned grammar release reads it as `Subtypes: Add`, so the
//! object would keep its printed creature types (#4009). For the Oracle ids in
//! [`MISREAD`] each `Add` of exactly one subtype becomes `Replace { Creature }`
//! on the decoded abilities, before they are lowered (`cda::subtypes` lowers it
//! as a set). A face of the list whose data has no such `Add` is left alone (the
//! entry can go: `tests/becomes.rs` says so); an `Add` of other than one subtype,
//! or beside another subtype edit in the same list of changes (a sign of "in
//! addition"), is refused. The `pool_lists_every_single_add` test prints every pool
//! card with the shape for a person to read.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use crate::ogram::FaceRec;

/// Oracle ids whose pinned reading adds the creature type it should set (#4009).
pub const MISREAD: &[&str] = &[
    "fb7070ab-c234-4d54-8cdc-caf106bf24a6",
    "6ad1d8d0-06c0-4804-af5f-60ffb358f371",
    "045bf1fd-f375-47a0-9983-7e2ebfed7854",
];

/// The subtypes of a `Subtypes` node that adds a list, else `None`.
fn added(v: &Value) -> Option<&[Value]> {
    if kind(v) != Some("Subtypes") {
        return None;
    }
    args(v).get("Add")?.arr()
}

/// The number of `Subtypes` adds under `v`.
pub fn count(v: &Value) -> usize {
    usize::from(added(v).is_some())
        + match v {
            Value::Arr(xs) => xs.iter().map(count).sum(),
            Value::Obj(kv) => kv.iter().map(|(_, x)| count(x)).sum(),
            _ => 0,
        }
}

/// Whether any node of `v` is a `Subtypes` add.
pub fn has_shape(v: &Value) -> bool {
    count(v) > 0
}

/// Whether `v` holds an add that is not of exactly one subtype, or is beside
/// another `Subtypes` edit of the same list.
fn odd(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => {
            let adds = xs.iter().filter(|x| added(x).is_some()).count();
            let edits = xs.iter().filter(|x| kind(x) == Some("Subtypes")).count();
            let wrong = xs.iter().filter_map(added).any(|l| l.len() != 1);
            (adds > 0 && edits > 1) || wrong || xs.iter().any(odd)
        }
        Value::Obj(kv) => kv.iter().any(|(_, x)| odd(x)),
        _ => false,
    }
}

/// Turns every `Subtypes` add under `v` into a replace of the creature types.
fn correct(v: &mut Value) {
    if let Some(list) = added(v).map(<[Value]>::to_vec) {
        let t = |s: &str, x| (s.to_string(), x);
        let set = Value::Obj(vec![t("Creature", Value::Arr(list))]);
        *v = Value::Obj(vec![
            t("kind", Value::Str("Subtypes".into())),
            t("args", Value::Obj(vec![t("Replace", set)])),
        ]);
        return;
    }
    match v {
        Value::Arr(xs) => xs.iter_mut().for_each(correct),
        Value::Obj(kv) => kv.iter_mut().for_each(|(_, x)| correct(x)),
        _ => {}
    }
}

/// The face with its creature-type adds made sets, when it is named and has
/// the shape; `None` when nothing is to be corrected. A named face with an
/// add of other than one subtype, or beside another subtype edit, is refused.
pub fn fix(f: &FaceRec) -> Result<Option<FaceRec>, Refusal> {
    // The wrong engine of `BecomesTypeKeepsOthers`: the add is lowered as read.
    if !MISREAD.contains(&f.oracle_id.as_str()) || crate::toggle::on("becomes-type-keeps-others") {
        return Ok(None);
    }
    let Some(abs) = f.card.get("abilities").filter(|a| has_shape(a)) else {
        return Ok(None);
    };
    if odd(abs) {
        return Err(shape("becomes subtype"));
    }
    let mut card = f.card.clone();
    if let Value::Obj(kv) = &mut card {
        kv.iter_mut()
            .filter(|(k, _)| k == "abilities")
            .for_each(|(_, a)| correct(a));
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
        meld: None,
        name: f.name.clone(),
    }))
}
