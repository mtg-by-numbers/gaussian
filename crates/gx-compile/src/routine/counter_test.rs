//! `gx-compile::routine::counter_test`: a `TEST` of "has a counter" on an
//! object that may have left (CR 122.1, 122.2, 608.2h).
//!
//! `TEST` reads the count off the object's slot, but a departed object has no
//! counters (CR 122.2) and the last-known information keeps no count, so "if
//! that creature had a counter" would read 0. The test compiles only for the
//! lone target of a body (an illegal lone target means the body does not
//! resolve, CR 608.2b) when no earlier op can have moved it, and for the
//! object the source is attached to; every other object refuses
//! `engine:counter test of a gone object`, never a wrong answer.

use super::Refusal;
use gx_ir::filter::{Filter, ObjRef};
use gx_prog::op::{Opcode, spec::EventKind as K};

/// The refusal.
const GONE: &str = "engine:counter test of a gone object";

/// Whether `f` names a count of counters anywhere in it.
pub(crate) fn in_filter(f: &Filter) -> bool {
    match f {
        Filter::Counters { .. } => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(in_filter),
        Filter::Not(x) => in_filter(x),
        _ => false,
    }
}

/// Whether the op a routine line names can move an object between zones.
pub(super) fn moves(line: &str) -> bool {
    let name = line.split_whitespace().next().unwrap_or("");
    Opcode::from_name(name).is_some_and(|op| op.info().emits & K::ZoneMove.mask() != 0)
}

/// Refuses a `TEST` of filter `f` on `o` when `o` may have left its zone: a
/// target after a line that can move an object or beside another target, or
/// an object that is not a target nor the one the source is attached to.
/// `targets` is how many targets the enclosing body announces.
pub(super) fn guard(
    o: ObjRef,
    f: &Filter,
    lines: &[String],
    targets: usize,
) -> Result<(), Refusal> {
    if !in_filter(f) {
        return Ok(());
    }
    let live = match o {
        ObjRef::Target(_) => targets == 1 && !lines.iter().any(|l| moves(l)),
        ObjRef::AttachedToSource => true,
        _ => false,
    };
    if live { Ok(()) } else { Err(GONE.into()) }
}
