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

/// Wrong engine (`for-each-spares-shroud`, CR 115.10a): an object a sweeper
/// merely affects is skipped when it has shroud, as if the sweeper targeted it.
fn shroud_spared(e: &gx_state::store::d06_layers::ChEntry) -> bool {
    gx_state::mutant::on("for-each-spares-shroud")
        && gx_view::chars::keywords(e) & gx_view::chars::kw::SHROUD != 0
}

/// Whether a wrong engine of the `each` loop rejects candidate `c` (entry `e`).
pub(super) fn fails(
    f: &pf::Filter,
    c: &pf::Candidate,
    e: &gx_state::store::d06_layers::ChEntry,
) -> bool {
    related_colour_fails(f, c) || shroud_spared(e)
}

/// Wrong engine (`group-member-rechecks-type`, CR 608.2k): an event-group
/// member that is no longer a creature is skipped, as if the trigger's filter
/// were tested again against its changed characteristics.
pub(super) fn lost_creature<D: Buffer + ?Sized>(d: &D, si: usize) -> bool {
    group_recheck()
        && gx_view::chars::get(&d.view(), si)
            .is_some_and(|e| gx_view::chars::types(&e) & crate::control::combat::ty::CREATURE == 0)
}

/// Engine point (CR 400.12): wrong, an action on a zone acts on its first
/// card only.
pub(super) fn first_card_only() -> bool {
    gx_state::mutant::on("zone-action-first-card-only")
}

/// Whether the wrong engine `group-member-rechecks-type` is on.
pub(super) fn group_recheck() -> bool {
    gx_state::mutant::on("group-member-rechecks-type")
}

/// Engine point `effect-reaches-phased-out` (CR 702.26e): wrong, the `each` loop sees a phased-out object and a
/// set takes it.
pub(in crate::exec) fn reaches_phased_out() -> bool {
    gx_state::mutant::on("effect-reaches-phased-out")
}

/// Whether the `each` loop skips slot `s`: an empty slot or a phased-out
/// object, and, as a wrong engine (`library-count-own-only`, CR 401.3), a
/// card in a library other than the counting controller's.
pub(super) fn unseen(s: &gx_state::store::d01_store_identity_zones::Slot, controller: u8) -> bool {
    s.zone == gx_state::zone::NONE
        || (s.status & gx_state::zone::status::PHASED_OUT != 0 && !reaches_phased_out())
        || (s.zone == gx_state::zone::library(usize::from(s.owner()))
            && s.owner() != controller
            && gx_state::mutant::on("library-count-own-only"))
}

/// The kick count a `KICKS` read gives for `total` kicks (CR 702.33e). Wrong
/// engine (`kick-count-read-as-kicked`): it reads only whether the spell was
/// kicked.
#[inline]
pub(super) fn kicks(total: u16) -> u32 {
    if gx_state::mutant::on("kick-count-read-as-kicked") {
        u32::from(total != 0)
    } else {
        u32::from(total)
    }
}
