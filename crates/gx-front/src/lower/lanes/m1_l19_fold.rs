//! `gx-front::lower::lanes::m1_l19_fold`: an `If` that reads what an optional
//! body's move made, moved into that body (CR 608.2c). Helper of `m1_l19`'s
//! walk; it lowers no parser kind of its own.
//!
//! An optional exile of a target, then an `If` on what was exiled, names the
//! move's object after an `Optional` body. A declined body moved nothing, so
//! the `If` is false there, but read outside the body it would see the target
//! still in its old zone: each such `If` (an empty `otherwise`) is appended to
//! the body, which `m1_l19` then marks as it marks any body.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_l19::moved_target;
use super::m1_thisway::with;
use crate::json::Value;
use crate::lower::{args, empty, kind};

/// The parser kinds this lane lowers: none.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: none; [`fold_optional`] is asked by `m1_l19`.
pub const HOOKS: Hooks = Hooks::NONE;

/// Whether `v` holds a `Result` node of the instruction `r`.
fn reads_result(v: &Value, r: i64) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("Result") && args(v).get("result").and_then(Value::int) == Some(r))
                || m.iter().any(|(_, x)| reads_result(x, r))
        }
        Value::Arr(xs) => xs.iter().any(|x| reads_result(x, r)),
        _ => false,
    }
}

/// `ins` with the `If`s that follow an `Optional` body, and read what a move of
/// one target in that body made, moved into the body (CR 608.2c). A body left
/// undone moved nothing, so the `If` is then false; read outside the body it
/// would see the target still in its old zone. `None` when nothing moves.
pub(super) fn fold_optional(ins: &[Value]) -> Option<Vec<Value>> {
    if left_outside() {
        return None;
    }
    let mut out: Vec<Value> = Vec::with_capacity(ins.len());
    let mut changed = false;
    let mut open: Option<(usize, i64)> = None;
    for inst in ins {
        if let Some((at, r)) = open {
            let read = kind(inst) == Some("If")
                && empty(args(inst).get("otherwise").and_then(|o| o.get("instructions")))
                && args(inst).get("condition").is_some_and(|c| reads_result(c, r));
            if read {
                out[at] = push_into_body(&out[at], inst.clone());
                changed = true;
                continue;
            }
            open = None;
        }
        if let Some((r, ..)) = optional_moved(inst) {
            open = Some((out.len(), r));
        }
        out.push(inst.clone());
    }
    changed.then_some(out)
}

/// #3536: credits each instruction of `orig` against its rewrite in `new`, the
/// body [`fold_optional`] folded and `m1_l19` then marked, once that lowered
/// (since `since`; a node is credited only where the lowering read its rewrite):
/// an `Optional`'s own instructions against the first of its new body's, and
/// each `If` folded into it against the rest, in order. Any other shape
/// credits nothing.
pub(super) fn credit(since: crate::fields::Mark, orig: &[Value], new: &[Value]) {
    if !crate::fields::is_armed() {
        return;
    }
    fn body(v: &Value) -> &[Value] {
        let b = args(v).get("body").and_then(|b| b.get("instructions"));
        b.and_then(Value::arr).unwrap_or(&[])
    }
    let (mut i, mut pairs) = (0, Vec::new());
    for n in new {
        let Some(o) = orig.get(i) else { return };
        let (ob, nb) = (body(o), body(n));
        let folded = nb.len().saturating_sub(ob.len());
        let fits = kind(o) == Some("Optional") && kind(n) == Some("Optional") && folded > 0;
        if !fits {
            pairs.push((o, n));
            i += 1;
            continue;
        }
        let Some(ifs) = orig.get(i + 1..=i + folded) else { return };
        pairs.push((o, n));
        pairs.extend(ob.iter().chain(ifs).zip(nb));
        i += 1 + folded;
    }
    if i == orig.len() {
        pairs.into_iter().for_each(|(o, n)| crate::fields::read_rewritten(since, o, n));
    }
}

/// Wrong lowering (scenario mutant): the `If`s stay after a declined body, and
/// read the move the body would have made.
pub(super) fn left_outside() -> bool {
    crate::toggle::on("optional-read-left-outside")
}

/// The last move of one target `inst`, an `Optional`, makes in its body.
pub(super) fn optional_moved(inst: &Value) -> Option<(i64, u8, bool)> {
    if kind(inst) != Some("Optional") {
        return None;
    }
    let body = args(inst).get("body")?.get("instructions")?.arr()?;
    body.iter().rev().find_map(moved_target)
}

/// The `Optional` `opt` with `inst` appended to its body.
pub(super) fn push_into_body(opt: &Value, inst: Value) -> Value {
    let a = args(opt);
    let body = a.get("body").unwrap_or(&Value::Null);
    let mut ins = body.get("instructions").and_then(Value::arr).unwrap_or(&[]).to_vec();
    ins.push(inst);
    with(opt, "args", with(a, "body", with(body, "instructions", Value::Arr(ins))))
}
