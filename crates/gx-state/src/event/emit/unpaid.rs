//! A declaration of attackers or blockers whose cost is being paid (10 "Flow"; CR 508.1i to
//! 508.1k, 509.1e to 509.1g).
//!
//! The chosen creatures become attacking or blocking creatures only once the whole cost is paid.
//! Their combat rows and status bits are written as they are chosen, and nothing more is stored:
//! the declaration frame, by its stage, says that they do not count yet. The views read
//! [`status`], and [`restage`] sets them dirty wherever that answer changes: on the way into the
//! payment and out of it (`gx-core::control::combat::pay`), and in a rollback across either.

use super::{DerivedRegions, Regions, combat_at, frame};
use crate::event::facet::{self, FacetSet};
use crate::store::ObjRef;
use crate::store::d01_store_identity_zones::Slot;
use crate::store::d04_control_stack::Control;
use crate::store::d10_combat::{FrameAttackers, FrameBlockers};
use crate::zone::status;
use core::mem::offset_of;

/// The kind byte and the payment stages (mana window, payment) of the `DeclareAttackers` frame;
/// `gx-core::control::combat::pay` asserts them.
pub const ATTACK: (u8, [u16; 2]) = (11, [4, 5]);
/// [`ATTACK`] for the `DeclareBlockers` frame.
pub const BLOCK: (u8, [u16; 2]) = (12, [3, 4]);

/// Where both frames hold the seat that declares.
pub const SEAT: usize = offset_of!(FrameAttackers, seat);
const _: () = assert!(SEAT == offset_of!(FrameBlockers, seat));

/// The status bits that do not count yet, and the seat whose creatures they do not count for.
pub type Unpaid = (u16, u8);

/// The declaration being paid for, if any. The frames of a mana ability can lie above it.
pub fn of(control: &Control, frames: &[u8]) -> Option<Unpaid> {
    let mut at = control.top;
    for _ in 0..control.depth {
        let f = frames.get(usize::from(at)..)?;
        let word = |i: usize| Some(u16::from_le_bytes([*f.get(i)?, *f.get(i + 1)?]));
        let kind = *f.first()?;
        for ((k, stages), bit) in [(ATTACK, status::ATTACKING), (BLOCK, status::BLOCKING)] {
            if kind == k {
                let pays = stages.contains(&word(frame::PC)?);
                // Engine point (CR 508.1k, 509.1g): wrong, a chosen creature attacks or blocks
                // before the cost is paid.
                let early = crate::mutant::on("declared-counts-before-the-cost-is-paid");
                return (pays && !early).then_some((bit, *f.get(SEAT)?));
            }
        }
        at = word(frame::BELOW)?;
    }
    None
}

/// `slot`'s status as the rules see it: without its attacking or blocking bit while the cost of
/// its declaration is being paid (CR 508.1k, 509.1g).
#[inline]
pub fn status(slot: &Slot, control: &Control, frames: &[u8]) -> u16 {
    if slot.status & (status::ATTACKING | status::BLOCKING) == 0 {
        return slot.status;
    }
    in_combat(slot, control, frames)
}

#[inline(never)]
fn in_combat(slot: &Slot, control: &Control, frames: &[u8]) -> u16 {
    match of(control, frames) {
        Some((bit, seat)) if seat == slot.controller() => slot.status & !bit,
        _ => slot.status,
    }
}

/// [`of`] for a store with a creature in combat; one byte pair read for any other.
#[inline]
pub(super) fn now<B: ?Sized>(r: &Regions<'_, B>) -> Option<Unpaid> {
    let n = r
        .combat
        .get(combat_at::N_COMBATANTS..combat_at::N_COMBATANTS + 2);
    if n.is_none_or(|n| n == [0, 0]) {
        return None;
    }
    of(r.control, r.frames)
}

/// Sets every creature in combat dirty: what [`status`] says of it may have changed. `derived`
/// alone is written. Returns the facet whose generation the caller bumps.
#[cold]
pub(super) fn mark<B: ?Sized>(r: &Regions<'_, B>, d: &mut DerivedRegions<'_>) -> FacetSet {
    for c in r.combatants.iter().filter(|c| c.obj != 0) {
        d.set_dirty_slot(usize::from(ObjRef::from_u32(c.obj).slot), facet::COMBAT);
    }
    facet::COMBAT
}

/// The payment of a declaration has just begun or ended: the views look at its creatures again.
pub fn restage<B: ?Sized>(r: &Regions<'_, B>, d: &mut DerivedRegions<'_>) {
    let f = mark(r, d);
    d.bump(f);
}
