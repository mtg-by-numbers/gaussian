//! The CR 122.1j hone counter: an Equipment with a hone counter on it gives
//! the creature it is attached to +1/+0, a built-in layer-7c effect
//! ([`super::builtin::BUILTIN_HONE_ROUTINE`]) that is no ability of the
//! Equipment: it comes from the counter, so it is indexed whatever the
//! permanent's abilities or face.
//!
//! One entry per Equipment with one or more hone counters, carrying the
//! count in `CeEntry::value` (CR 122.1j gives +1/+0 per hone counter, like
//! 122.1a, not one effect for all of them; the walk reads `value` as the
//! first register of the +N/+0 part, and a count change rebuilds the entry
//! through `facet::COUNTERS`), sourced by the Equipment with the
//! `ATTACHED` filter, so the walk resolves its host and follows an `Attach`
//! or `Unattach`.
//!
//! Cost: one `attached` load per slot the build visits, then three cell
//! compares and a spill walk for an attached one.

use super::build::Builder;
use super::{NO_RECORD, builtin, part_of};
use crate::derive::{DeriveError, Facts, Program};
use crate::sba_cand::counter;
use gx_state::event::emit::ce_scope;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone::{self, END, status};

/// Whether `slot` is a battlefield Equipment with a hone counter attached to
/// something: the shape the hone effect is carried by (CR 122.1j, 301.5a).
/// A phased-out permanent does not exist (CR 702.26b), and a face-down one is
/// a 2/2 creature with no types (CR 708.2a), so neither is an Equipment that
/// could carry one.
#[inline]
pub fn here(facts: &Facts<'_>, slot: &Slot) -> bool {
    slot.attached != ObjRef::NONE.to_u32()
        && slot.zone == zone::battlefield(facts.n)
        && slot.status & (status::PHASED_OUT | status::FACE_DOWN) == 0
        && has_hone(facts, slot)
}

/// How many hone counters `slot` carries, clamped to the entry's `i16` value.
#[inline]
fn hone_count(facts: &Facts<'_>, slot: &Slot) -> i16 {
    // Fits: `.min(i16::MAX)` bounds the count before the cast.
    counter::counters_in(facts.counter_spill, slot, counter::HONE).min(i16::MAX as u32) as i16
}

/// Whether `slot` carries at least one hone counter (CR 122.1j): three inline
/// cell compares, then the spill chain, like every other counter read.
#[inline]
pub fn has_hone(facts: &Facts<'_>, slot: &Slot) -> bool {
    if slot.counters_0 | slot.counters_1 | slot.counters_2 == 0 && slot.spill == END {
        return false;
    }
    counter::counters_in(facts.counter_spill, slot, counter::HONE) != 0
}

/// Adds slot `si`'s hone effect for `effect`; `false` when it carries none.
pub(super) fn add(
    b: &mut Builder<'_>,
    prog: &dyn Program,
    facts: &Facts<'_>,
    slot: &Slot,
    si: usize,
    effect: u16,
) -> Result<bool, DeriveError> {
    if !here(facts, slot) {
        return Ok(false);
    }
    let routine = builtin::BUILTIN_HONE_ROUTINE;
    let Some(p) = part_of(prog, routine, 0) else {
        return Ok(false);
    };
    b.mark(prog, Some(&p), p.layer);
    b.push(CeEntry {
        src: ObjRef {
            slot: si as u16,
            incarnation: slot.incarnation,
        }
        .to_u32(),
        ts: slot.timestamp,
        scope: ce_scope::NONE,
        routine,
        part: 0,
        layer: p.layer,
        record: NO_RECORD,
        filter: 0,
        order: 0,
        value: hone_count(facts, slot),
        flags: 0,
        zones: super::zone_bit_of(slot.zone, facts.n),
        text_map: 0,
        cluster: 0,
        effect,
        reserve: 0,
    })?;
    Ok(true)
}
