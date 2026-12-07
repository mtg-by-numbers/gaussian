//! The wrong-engine switches of the `each` loop and query ops
//! (`colour-test-reads-related`,
//! `group-member-rechecks-type`), named by their CR clause.
//!
//! Design: [02 "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue)
//! and "Filters in routines"; see `each.rs`.

use gx_prog::filter as pf;
use gx_view::derive::Buffer;

/// Wrong engine (`colour-test-reads-related`, CR 608.2j): a colour literal also
/// rejects a candidate with another colour, as if the test read related ones.
pub(super) fn related_colour_fails(f: &pf::Filter, c: &pf::Candidate) -> bool {
    gx_state::mutant::on("colour-test-reads-related")
        && c.sig & (1u128 << (pf::sig::COLOURS + 6)) != 0
        && f.clauses
            .iter()
            .take(usize::from(f.n))
            .any(|cl| cl.mask & (0x1fu128 << pf::sig::COLOURS) != 0)
}

/// Wrong engine (`group-member-rechecks-type`, CR 608.2k): an event-group
/// member that is no longer a creature is skipped, as if the trigger's filter
/// were tested again against its changed characteristics.
pub(super) fn lost_creature<D: Buffer + ?Sized>(d: &D, si: usize) -> bool {
    group_recheck()
        && gx_view::chars::get(&d.view(), si)
            .is_some_and(|e| gx_view::chars::types(&e) & crate::control::combat::ty::CREATURE == 0)
}

/// Whether the wrong engine `group-member-rechecks-type` is on.
pub(super) fn group_recheck() -> bool {
    gx_state::mutant::on("group-member-rechecks-type")
}
