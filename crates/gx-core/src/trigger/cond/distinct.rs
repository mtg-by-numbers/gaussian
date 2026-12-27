//! An intervening "if" on how many different values the objects of a set have (CR 603.4):
//! powers (CR 208.1), card types (CR 205.2a) or names (CR 201.2), counted as a resolving
//! `COUNT_DISTINCT` counts them (`crate::exec::query`).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_prog::filter::{FilterCx, values};
use gx_prog::spell::{Cond, cond};
use gx_state::event::EmitStore;
use gx_view::chars::values::Values;
use gx_view::derive::{Program, View};

/// The `values` code a condition kind counts, if it is one of these.
pub(super) const fn property(kind: u8) -> Option<u8> {
    Some(match kind {
        cond::DISTINCT_POWERS => values::POWERS,
        cond::DISTINCT_TYPES => values::CARD_TYPES,
        cond::DISTINCT_NAMES => values::NAMES,
        cond::DISTINCT_MANA_VALUES => values::MANA_VALUES,
        cond::DISTINCT_COLOURS => values::COLOURS,
        cond::ONE_NAME => values::ONE_NAME,
        cond::ONE_CREATURE_TYPE => values::ONE_CREATURE_TYPE,
        _ => return None,
    })
}

/// Whether the number of different values `c` asks for, among the objects its filter names,
/// compares with its value.
#[cold]
#[inline(never)]
pub(super) fn holds<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
) -> bool {
    let Some(property) = property(c.kind) else {
        return false;
    };
    let mut seen = Values::new(property);
    // Engine point (CR 603.4): counts the objects, not their different values.
    let every = gx_state::mutant::on("distinct-if-counts-objects");
    super::each_passing(g, v, prog, &c.filter, cx, |_, e| {
        // Past the most values told apart, one more changes no answer: no card asks for so many.
        let _ = seen.add(prog, e, every);
    });
    super::compare(seen.number() as i32, c.cmp, c.value)
}
