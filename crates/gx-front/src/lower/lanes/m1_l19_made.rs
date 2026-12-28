//! `gx-front::lower::lanes::m1_l19_made`: the instructions whose made object a
//! later read finds (CR 400.7, 406.1, 608.2c), asked by `m1_l19`'s walk; it
//! lowers no parser kind of its own.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::{args, kind};

/// This lane's hooks: none; the functions are asked by `m1_l19`.
pub const HOOKS: Hooks = Hooks::NONE;

/// The `result` id of an instruction that manifests, cloaks or manifests
/// dread one card (CR 701.40a, 701.58a, 701.62a): the object it made is the
/// one a later instruction reads. A manifest of a count or of another
/// player's library lowers to something the compiler refuses.
pub(super) fn manifest_result(inst: &Value) -> Option<i64> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = a.get("operation")?;
    let dread = kind(op) == Some("Keyword")
        && args(op)
            .get("action")
            .is_some_and(|x| x.get("ManifestDread").is_some());
    (kind(op) == Some("Manifest") || dread)
        .then(|| a.get("result")?.int())
        .flatten()
}

/// The `result` id of an instruction that exiles the top card (count 1) of a
/// library face up (CR 406.1, 406.2, 608.2c): a later instruction reads the
/// exiled card as `ObjRef::Exiled(n)`.
pub(super) fn exile_top_result(inst: &Value) -> Option<i64> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = a.get("operation")?;
    if kind(op) != Some("Move") {
        return None;
    }
    let m = args(op);
    if !crate::lower::library::is_exile_top(m) {
        return None;
    }
    let count = args(m.get("objects")?).get("count")?;
    (kind(count) == Some("Constant") && args(count).int() == Some(1))
        .then(|| a.get("result")?.int())
        .flatten()
}

/// The `result` id of an instruction that exiles the source face up, or the card
/// its own event made (the node carries the mark `own`): a later instruction finds
/// that card as what the source became (CR 400.7, 400.7e, 406.3).
pub(super) fn exile_self_result(inst: &Value, own: &str) -> Option<i64> {
    let a = args(inst);
    let op = a.get("operation")?;
    let m = args(op);
    let face_up = m.get("destination")?.get("Exile")?.get("visibility")?.str() == Some("FaceUp");
    let one = m.get("objects")?;
    let itself = kind(one) == Some("One")
        && (kind(args(one)) == Some("Source") || args(one).get(own).is_some());
    (kind(inst) == Some("Effect") && kind(op) == Some("Move") && face_up && itself)
        .then(|| a.get("result")?.int())
        .flatten()
}

/// The `result` id of an instruction that returns the source, the object
/// the trigger's event moved, or the card a reveal of the top card showed, to the battlefield (CR 400.7, 603.6c, 608.2c): a
/// later instruction reads the object that arrived as `ObjRef::Returned(n)`.
pub(super) fn return_result(inst: &Value) -> Option<i64> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = a.get("operation")?;
    let m = args(op);
    if kind(op) != Some("Move") || m.get("destination")?.get("Battlefield").is_none() {
        return None;
    }
    let one = m.get("objects")?;
    let own = match (kind(one), kind(args(one))) {
        (Some("One"), Some("Source" | "EventDestination")) => true,
        (Some("One"), Some("Query")) => args(args(one))
            .get("objects")
            .is_some_and(|o| kind(o) == Some("InZone")),
        // CR 701.20a, 608.2c: the one card a reveal of the top card showed.
        (Some("Observed"), _) => true,
        _ => false,
    };
    own.then(|| a.get("result")?.int()).flatten()
}

/// The `result` id and target of an instruction that returns to the battlefield the card an earlier
/// instruction exiled ("exile target creature. Return it to the battlefield"), `target` that of the
/// earlier move: what became of the target is now the permanent that returned (CR 400.7, 608.2c).
pub(super) fn moved_back(inst: &Value, target: impl Fn(i64) -> Option<u8>) -> Option<(i64, u8)> {
    let a = args(inst);
    let op = a.get("operation").filter(|o| kind(inst) == Some("Effect") && kind(o) == Some("Move"))?;
    args(op).get("destination")?.get("Battlefield")?;
    let from = args(op).get("objects").filter(|o| kind(o) == Some("InZone"))?;
    let card = args(from).get("objects").filter(|o| kind(o) == Some("Transition"))?;
    let exiled = args(from).get("zone")?.str() == Some("Exile") && args(card).get("phase")?.str() == Some("After");
    let slot = target(args(card).get("result")?.int()?).filter(|_| exiled)?;
    Some((a.get("result")?.int()?, slot))
}

/// The `result` id of an amass instruction (CR 701.47a): the Army it chooses
/// and grows is the object a later instruction reads, as the pick of a
/// permanent is (`ObjRef::Picked`, CR 608.2c). An amass nothing reads has a
/// result id no `Result` names; it is still counted, as `gx-compile` pins the
/// Army of every amass of a body that reads a pick.
pub(super) fn amass_result(inst: &Value) -> Option<i64> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = a.get("operation")?;
    let amass = kind(op) == Some("Keyword")
        && args(op).get("action").is_some_and(|x| x.get("Amass").is_some());
    amass.then(|| a.get("result")?.int()).flatten()
}
