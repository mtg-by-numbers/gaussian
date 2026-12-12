//! A damage instruction whose source is a target and whose recipient is that
//! same target (CR 608.2c, 120.3). The pinned grammar release reads "target
//! creature you control deals damage equal to its power to that permanent"
//! with the recipient as the dealer's own target slot, not the first target;
//! lowering that would have the creature hit itself. A face with this shape
//! and no "itself" in its text is refused by name, by Oracle id: [`MISREAD`].
//! The `pool_has_no_unlisted_self_damage` test in `tests/selfhit.rs` lists
//! every pool card with the shape and fails on one that neither says
//! "itself" nor is named here. Remove an id when the release reads it right.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};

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

/// Whether a `DealDamage` node's recipient is its own source target.
fn hits_its_source(op: &Value) -> bool {
    let a = args(op);
    let Some(src) = target(a.get("source")) else {
        return false;
    };
    let Some(r) = a.get("recipients") else {
        return false;
    };
    if kind(r) != Some("Objects") {
        return false;
    }
    let one = args(r);
    kind(one) == Some("One") && target(Some(args(one))) == Some(src)
}

/// Whether any node of `v` is a `DealDamage` that hits its own source target.
pub fn has_shape(v: &Value) -> bool {
    if kind(v) == Some("DealDamage") && hits_its_source(v) {
        return true;
    }
    match v {
        Value::Arr(xs) => xs.iter().any(has_shape),
        Value::Obj(kv) => kv.iter().any(|(_, x)| has_shape(x)),
        _ => false,
    }
}

/// The refusal for a named face whose abilities have the shape.
pub fn check(oracle_id: &str, abilities: &[Value]) -> Result<(), Refusal> {
    if MISREAD.contains(&oracle_id) && abilities.iter().any(has_shape) {
        return Err(shape("source target deals damage to itself without itself"));
    }
    Ok(())
}
