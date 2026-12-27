//! `gx-front::lower::ability::nest`: the effect index a keyword action reads of
//! its own earlier effects, in the body it lands in (CR 608.2c). The compile
//! numbers a body's top-level effects, and an effect inside a nested body takes
//! its enclosing top-level effect's number (`this_way.at`).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Effect, Refusal, Value, effects_of, kind};
use crate::lower::flow;
use crate::lower::keyword_act;

thread_local! {
    /// The index of the top-level effect whose nested body is being lowered.
    static ENCLOSING: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// One `Operation`'s effects as they land at index `base` of a body (or of the
/// top-level effect `enclosing` holds): a keyword action's own reads of its
/// earlier effects name them in the body (CR 608.2c).
pub(super) fn effects_at(
    op: &Value,
    base: usize,
    enclosing: Option<usize>,
) -> Result<Vec<Effect>, Refusal> {
    // A clash's "if you win" effects are a nested body (CR 701.30d).
    if kind(op) == Some("Clash") {
        let prev = ENCLOSING.replace(enclosing.or(Some(base)));
        let r = crate::lower::clash::effect(super::args(op));
        ENCLOSING.set(prev);
        return r.map(|e| vec![e]);
    }
    if let Some(r) = crate::lower::library::exile_with_counters(op, enclosing.unwrap_or(base)) {
        return r;
    }
    let mut list = effects_of(op)?;
    if kind(op) == Some("Keyword") {
        let at = |i: u8| enclosing.unwrap_or(base + usize::from(i));
        keyword_act::rebase(&mut list, &at)?;
    }
    Ok(list)
}

/// A conditional or a choice at index `at` of a body: what its nested bodies
/// read of their own effects is numbered by the top-level effect that holds
/// them (the compile's `this_way.at`).
pub(super) fn nested(
    inst: &Value,
    at: usize,
    enclosing: Option<usize>,
) -> Option<Result<Effect, Refusal>> {
    let prev = ENCLOSING.replace(enclosing.or(Some(at)));
    let r = flow::instruction(inst);
    ENCLOSING.set(prev);
    r
}

/// The top-level effect index whose nested body is being lowered, if any.
pub(super) fn enclosing() -> Option<usize> {
    ENCLOSING.get()
}
