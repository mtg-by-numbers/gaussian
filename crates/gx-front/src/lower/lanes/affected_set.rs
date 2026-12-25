//! `gx-front::lower::lanes::affected_set`: "those creatures" after an instruction
//! that acted on a set, when the set read again would be another one (CR 608.2c,
//! 611.2c).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `Affected(r)`, `r` an earlier `CreateContinuousEffect` or `SetTapped` of the same body that lowers to one effect | `ObjSet::Affected(i)`, `i` that effect's index: the group fixed as the effect began |
//!
//! `sb_affected` answers first: a set nothing in between can change is read again
//! by its description. This lane has the rest ("gain control of all artifacts
//! your opponents control; untap them"), also a read inside an `If` arm and in the
//! paid text of an overload ([`body`], CR 702.96a). Any
//! other instruction named this way keeps the `ObjectSet::Affected` refusal, and
//! `gx-compile::routine::affected` refuses a group it does not keep.
//!
//! `m1_thisway` finds the reads, shifts their marks and asks [`resolve`].
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::m1_thisway::{EFFECT, Swap, index, map_node, mover, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, kind};
use gx_ir::filter::ObjSet;

/// The parser kinds this lane lowers.
pub const KINDS: &[&str] = &["ObjectSet::Affected"];

/// This lane's hooks: it reads the marks [`resolve`] leaves.
pub const HOOKS: Hooks = Hooks {
    set: Some(set),
    ..Hooks::NONE
};

/// The operations whose group this lane reads.
const ACTS: &[&str] = &["CreateContinuousEffect", "SetTapped"];

/// Whether `v` is a set read this lane has not marked. The object `Affected` of
/// an effect's own change has no argument and is not one.
pub(super) fn is_read(v: &Value) -> bool {
    kind(v) == Some("Affected") && args(v).int().is_some() && v.get(EFFECT).is_none()
}

/// The marked copy of node `n`, read by instruction `j` of `ins`.
pub(super) fn resolve(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    if !is_read(n) {
        return Ok(None);
    }
    let Some(r) = args(n).int() else {
        return Ok(None);
    };
    Ok(mover(ins, j, r, ACTS)?.map(|(at, _)| with(n, EFFECT, Value::Int(at))))
}

/// The body `b` of a paid branch (an overload's text) with this lane's reads of its
/// own earlier instructions marked; `None` when it holds none.
pub(in crate::lower) fn body(b: &Value) -> Swap<Value> {
    let ins = b.get("instructions").and_then(Value::arr).unwrap_or(&[]);
    let mut out = ins.to_vec();
    let mut changed = false;
    for (j, x) in out.iter_mut().enumerate() {
        if let Some(new) = map_node(x, &mut |n| resolve(ins, j, n))? {
            *x = new;
            changed = true;
        }
    }
    Ok(changed.then(|| with(b, "instructions", Value::Arr(out))))
}

/// An `ObjectSet` of this lane.
fn set(v: &Value) -> Answer<ObjSet> {
    (kind(v) == Some("Affected") && v.get(EFFECT).is_some()).then(|| index(v).map(ObjSet::Affected))
}
