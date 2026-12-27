//! A declaration of attackers or blockers whose cost is being paid (10 "Flow"; CR 508.1i to
//! 508.1k, 509.1e to 509.1g).
//!
//! The chosen creatures become attacking or blocking creatures only once the whole cost is paid.
//! Their combat rows and status bits are written as they are chosen, and nothing more is stored:
//! the declaration frame, by its stage, says that they do not count yet. The views read
//! `gx-view`'s `Facts::status`, and [`restage`] sets them dirty wherever that answer changes: on the way into the
//! payment and out of it (`gx-core::control::combat::pay`), and in a rollback across either.

use super::{DerivedRegions, Regions, combat_at, frame};
use crate::event::facet::{self, FacetSet};
use crate::store::ObjRef;
use crate::store::d04_control_stack::Control;
use crate::store::d10_combat::{Combatant, FrameAttackers, FrameBlockers};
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

/// The stage and the seat of the declaration frame on the stack, if any, and the status bit its
/// creatures get. The frames of a mana ability can lie above it.
fn declaration(control: &Control, frames: &[u8]) -> Option<(bool, Unpaid)> {
    let mut at = control.top;
    for _ in 0..control.depth {
        let f = frames.get(usize::from(at)..)?;
        let word = |i: usize| Some(u16::from_le_bytes([*f.get(i)?, *f.get(i + 1)?]));
        let kind = *f.first()?;
        for ((k, stages), bit) in [(ATTACK, status::ATTACKING), (BLOCK, status::BLOCKING)] {
            if kind == k {
                return Some((stages.contains(&word(frame::PC)?), (bit, *f.get(SEAT)?)));
            }
        }
        at = word(frame::BELOW)?;
    }
    None
}

/// Whether attackers are being declared, at any stage: those chosen do not attack yet (CR 508.1k).
pub(super) fn declares_attackers(control: &Control, frames: &[u8]) -> bool {
    declaration(control, frames).is_some_and(|(_, (bit, _))| bit == status::ATTACKING)
}

/// The declaration being paid for, if any.
pub fn of(control: &Control, frames: &[u8]) -> Option<Unpaid> {
    // Engine point (CR 508.1k, 509.1g): wrong, a chosen creature attacks or blocks before the
    // cost is paid.
    let early = crate::mutant::on("declared-counts-before-the-cost-is-paid");
    let (pays, who) = declaration(control, frames)?;
    (pays && !early).then_some(who)
}

/// The facets an undo bumps: `facets`, what it restored, and the combat facet when it put a
/// declaration frame back, whose creatures may count again or no longer. Only an undo that
/// restored a frame or the control header asks. A declaration that began after the mark needs
/// nothing here: its creatures were chosen after it too, and their own records set them dirty.
/// Its arguments are the parts it reads: the whole of [`Regions`], handed to a call, would be
/// written to memory in every undo.
#[inline(always)]
pub(super) fn undone<B: ?Sized>(
    r: &Regions<'_, B>,
    d: &mut DerivedRegions<'_>,
    facets: FacetSet,
) -> FacetSet {
    let n = combat_at::N_COMBATANTS;
    if facets & facet::CONTROL == 0 || r.combat.get(n..n + 2).is_none_or(|n| n == [0, 0]) {
        return facets;
    }
    facets | reframed(r.control, r.frames, r.combatants, d)
}

#[inline(never)]
fn reframed(
    control: &Control,
    frames: &[u8],
    rows: &[Combatant],
    d: &mut DerivedRegions<'_>,
) -> FacetSet {
    match declaration(control, frames) {
        Some(_) => mark(rows, d),
        None => 0,
    }
}

/// Sets every creature in combat dirty: what [`status`] says of it may have changed. `derived`
/// alone is written. Returns the facet whose generation the caller bumps.
#[cold]
fn mark(rows: &[Combatant], d: &mut DerivedRegions<'_>) -> FacetSet {
    for c in rows.iter().filter(|c| c.obj != 0) {
        d.set_dirty_slot(usize::from(ObjRef::from_u32(c.obj).slot), facet::COMBAT);
    }
    facet::COMBAT
}

/// The payment of a declaration has just begun or ended: the views look at its creatures again.
pub fn restage<B: ?Sized>(r: &Regions<'_, B>, d: &mut DerivedRegions<'_>) {
    let f = mark(r.combatants, d);
    d.bump(f);
}
