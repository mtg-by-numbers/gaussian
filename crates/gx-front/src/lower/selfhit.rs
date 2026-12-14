//! A damage instruction whose source is a target and whose recipient is that
//! same target (CR 608.2c, 120.3). In one card the pinned grammar release
//! names the dealer's own target slot as the recipient where the first target
//! is meant; lowering that as read would have the creature hit itself (#4417). For the
//! Oracle ids in [`MISREAD`] the recipient is corrected to the other target
//! (slot 0, index 0) on the decoded abilities, before they are lowered. A
//! face of the list whose data no longer has the shape is left alone (the
//! entry can go: `tests/selfhit.rs` says so); one that has it without exactly
//! two target slots is refused. The `pool_has_no_unlisted_self_damage` test
//! lists every pool card with the shape that neither says "itself" nor is named.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use crate::ogram::FaceRec;

/// Oracle ids whose pinned reading deals the damage to the dealer (#4417).
pub const MISREAD: &[&str] = &["6b4f1569-2025-46a8-89ba-79859208b04e"];

/// The slot and index of a `Target` node.
fn target(v: Option<&Value>) -> Option<(i64, i64)> {
    let v = v?;
    if kind(v) != Some("Target") {
        return None;
    }
    let a = args(v);
    Some((a.get("slot")?.int()?, a.get("index")?.int()?))
}

/// The `One` node of a `DealDamage` whose recipient is its own source target.
fn hit_self(op: &Value) -> Option<&Value> {
    if kind(op) != Some("DealDamage") {
        return None;
    }
    let a = args(op);
    let src = target(a.get("source"))?;
    let r = a.get("recipients")?;
    if kind(r) != Some("Objects") {
        return None;
    }
    let one = args(r);
    (kind(one) == Some("One") && target(Some(args(one))) == Some(src)).then_some(one)
}

/// Whether any node of `v` is a `DealDamage` that hits its own source target.
pub fn has_shape(v: &Value) -> bool {
    if hit_self(v).is_some() {
        return true;
    }
    match v {
        Value::Arr(xs) => xs.iter().any(has_shape),
        Value::Obj(kv) => kv.iter().any(|(_, x)| has_shape(x)),
        _ => false,
    }
}

/// The number of target slots the abilities announce.
fn slots(v: &Value) -> usize {
    match v {
        Value::Arr(xs) => xs.iter().map(slots).sum(),
        Value::Obj(kv) => kv
            .iter()
            .map(|(k, x)| match (k.as_str(), x) {
                ("targets", Value::Arr(ts)) => ts.len(),
                _ => slots(x),
            })
            .sum(),
        _ => 0,
    }
}

/// The `args` of the `One` node under a `DealDamage` node's `recipients`.
fn recipient_one(op: &mut Value) -> Option<&mut Value> {
    let Value::Obj(kv) = op else { return None };
    let (_, a) = kv.iter_mut().find(|(k, _)| k == "args")?;
    let Value::Obj(kv) = a else { return None };
    let (_, r) = kv.iter_mut().find(|(k, _)| k == "recipients")?;
    let Value::Obj(kv) = r else { return None };
    let (_, objs) = kv.iter_mut().find(|(k, _)| k == "args")?;
    let Value::Obj(kv) = objs else { return None };
    kv.iter_mut().find(|(k, _)| k == "args").map(|(_, one)| one)
}

/// Points the recipient of every self-hitting `DealDamage` at slot 0, index 0.
fn correct(v: &mut Value) {
    if hit_self(v).is_some() {
        if let Some(one) = recipient_one(v) {
            let t = |s: &str, x| (s.to_string(), x);
            let args = Value::Obj(vec![t("slot", Value::Int(0)), t("index", Value::Int(0))]);
            *one = Value::Obj(vec![
                t("kind", Value::Str("Target".into())),
                t("args", args),
            ]);
        }
        return;
    }
    match v {
        Value::Arr(xs) => xs.iter_mut().for_each(correct),
        Value::Obj(kv) => kv.iter_mut().for_each(|(_, x)| correct(x)),
        _ => {}
    }
}

/// The face with its self-hitting recipients corrected, when it is named and
/// has the shape; `None` when nothing is to be corrected. A named face with
/// the shape and not exactly two target slots is refused.
pub fn fix(f: &FaceRec) -> Result<Option<FaceRec>, Refusal> {
    if !MISREAD.contains(&f.oracle_id.as_str()) {
        return Ok(None);
    }
    let Some(abs) = f.card.get("abilities").filter(|a| has_shape(a)) else {
        return Ok(None);
    };
    if slots(abs) != 2 {
        return Err(shape("source target deals damage to itself without itself"));
    }
    let mut card = f.card.clone();
    if let Value::Obj(kv) = &mut card {
        kv.iter_mut()
            .filter(|(k, _)| k == "abilities")
            .for_each(|(_, a)| correct(a));
    }
    // A dealer in slot 0 would be pointed at itself again: not this misreading.
    if card.get("abilities").is_some_and(has_shape) {
        return Err(shape("source target deals damage to itself without itself"));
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
