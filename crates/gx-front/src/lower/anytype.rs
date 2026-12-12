//! One card's text says "any type" and its decoded reading says `AnyColor`
//! (#4509; CR 609.4b, 107.4c), so {C} in a cost could not be paid. For the
//! Oracle ids in [`MISREAD`] each `AnyColor` becomes `AnyType` on the decoded
//! abilities, before they are lowered; a face whose data already says
//! `AnyType` is left alone (the entry can go). `tests/anytype.rs` pins the
//! counts by kind.

use crate::json::Value;
use crate::lower::Refusal;
use crate::ogram::FaceRec;

/// Oracle ids whose pinned reading says `AnyColor` where the text says any type.
pub const MISREAD: &[&str] = &["4f890d42-e4f1-4eed-aa6c-718865de8927"];

/// The number of `spend_as` nodes under `v` that read `kind`.
pub fn count(v: &Value, kind: &str) -> usize {
    match v {
        Value::Arr(xs) => xs.iter().map(|x| count(x, kind)).sum(),
        Value::Obj(kv) => kv
            .iter()
            .map(|(k, x)| usize::from(k == "spend_as" && x.str() == Some(kind)) + count(x, kind))
            .sum(),
        _ => 0,
    }
}

/// `v` with every `spend_as` of `AnyColor` made `AnyType`.
fn correct(v: &mut Value) {
    match v {
        Value::Arr(xs) => xs.iter_mut().for_each(correct),
        Value::Obj(kv) => kv.iter_mut().for_each(|(k, x)| {
            if k == "spend_as" && x.str() == Some("AnyColor") {
                *x = Value::Str("AnyType".into());
            } else {
                correct(x);
            }
        }),
        _ => {}
    }
}

/// The face with its `AnyColor` spends made `AnyType`, when it is named and has
/// one; `None` when nothing is to be corrected.
pub fn fix(f: &FaceRec) -> Result<Option<FaceRec>, Refusal> {
    if !MISREAD.contains(&f.oracle_id.as_str()) {
        return Ok(None);
    }
    if !f
        .card
        .get("abilities")
        .is_some_and(|a| count(a, "AnyColor") > 0)
    {
        return Ok(None);
    }
    let mut card = f.card.clone();
    if let Value::Obj(kv) = &mut card {
        kv.iter_mut()
            .filter(|(k, _)| k == "abilities")
            .for_each(|(_, a)| correct(a));
    }
    Ok(Some(FaceRec { card, ..f.clone() }))
}
