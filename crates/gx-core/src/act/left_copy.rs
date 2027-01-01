//! `gx-core::act::left_copy`: the copy effect, newer than its entry, that a permanent was under as it left
//! (CR 603.10a, 607.5, 613.2a).
//!
//! Its abilities trigger as it leaves and are put on the stack after that, when no effect is on it any more. One
//! that a copy effect gave it is linked to nothing the permanent chose or exiled before. So [`note`] writes
//! `marks::link::MADE_UNLINKED` on the object that leaves, with the batch that moves it, and
//! `gx_view::chars::chosen::Choices::copied` reads it. The turn sweep frees it; the stack is empty by then.
//!
//! Only a program with an ability linked to cards in exile has rows (`gx_prog::rare::LINKED`): any other pays
//! one test of that bit.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md).

use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::zone;

use super::{ActError, lki};
use crate::chosen;

/// Keeps, before `rows` are written, the copy effect on each permanent they take away.
#[cold]
#[inline(never)]
pub(super) fn note<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    rows: &[Event],
    batch: u16,
) -> Result<(), ActError> {
    // Engine point (CR 603.10a): wrong, a permanent that left was no copy.
    if gx_state::mutant::on("left-copy-not-kept") {
        return Ok(());
    }
    for ev in rows.iter().filter(|ev| lki::is_object_move(ev)) {
        let effect = {
            let r = g.regions();
            // Where it is first: most moves are of cards that were no permanents.
            let there = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(ev.a))
                .and_then(|si| r.slots.get(usize::from(si)))
                .is_some_and(|s| s.zone == zone::battlefield(r.n));
            if !there {
                continue;
            }
            chosen::choices(&r).copied(ev.a)
        };
        if let Some(effect) = effect {
            emit::<J, L, G>(g, d, log, &chosen::unlinked_row(ev.a, effect, batch), &[])
                .map_err(|err| ActError::Emit { row: 0, err })?;
        }
    }
    Ok(())
}
