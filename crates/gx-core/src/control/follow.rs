//! `gx-core::control::follow`: the store controller follows layer 2 (CR
//! 613.1b, 108.4, 110.2).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) "Control
//! follow"; rules: [613](../../../../docs/rules/613-layers.md).
//!
//! Layer 2 decides who controls a permanent (`chars`, D12); the store's
//! controller is what the folds that depend on control read: summoning
//! sickness and its clear at turn begin (302.6), removal from combat (506.4),
//! the untap and the leaving seat. [`sync`] runs where the state-based
//! actions are checked (the 117.5 hook and the cleanup's 514.3a check, both
//! through `sba::check`), so it runs after every batch that can change a
//! layer-2 result and before any player receives priority or the turn moves
//! on: each permanent whose `chars` controller differs from the store's gets
//! one `ControlChange` row, all in one batch. An effect that ends returns
//! control the same way (the fold keeps the base in `ctl_base`).
//!
//! Cost: one `ce` pull (the `sba_cand` pull right after needs it anyway) and
//! one header bit ([`gx_view::ce::controls`]) per check; with no control
//! effect in the entry list that is all, no walk. With one, a walk of the
//! battlefield segment: one `chars` controller byte read per permanent, plus
//! one `ControlChange` per permanent that changes hands.

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::derive::{Buffer, ViewId};

use super::{Ctx, GameStore, StepError};

/// Rows gathered per walk; a longer list is finished by the next walk.
const ROWS: usize = 32;

/// CR 613.1b: emits a `ControlChange` for every permanent whose layer-2
/// controller is not the store's; nothing when no entry changes control.
pub fn sync<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    cx.pull(ViewId::Ce)?;
    if !gx_view::ce::controls(&cx.d.view()) {
        return Ok(());
    }
    loop {
        cx.pull(ViewId::Chars)?;
        let mut rows = [(0u32, 0u8); ROWS];
        let n = gather(cx, &mut rows);
        let Some(found) = rows.get(..n).filter(|r| !r.is_empty()) else {
            return Ok(());
        };
        let b = cx.batch()?;
        for &(obj, seat) in found {
            debug_assert!(
                !crate::exec::each::left(cx.g, seat),
                "CR 800.4b: ControlChange for departed seat {seat}"
            );
            let ev = Event::new(K::ControlChange, b).with_a(obj).with_seat(seat);
            cx.emit_with(&ev, &[])?;
        }
        if n < ROWS {
            return Ok(());
        }
    }
}

/// Fills `rows` with (object, layer-2 controller) for permanents whose
/// store controller differs, in ascending slot order; returns how many.
fn gather<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &mut [(u32, u8); ROWS],
) -> usize {
    let bf = zone::battlefield(cx.layout_seats());
    let view = cx.d.view();
    let r = cx.g.regions();
    let mut n = 0;
    for &slot in zone::segment(r.order, r.zones, r.index, bf) {
        let si = usize::from(slot);
        let Some(s) = r.slots.get(si) else {
            continue;
        };
        let Some(ctl) = gx_view::chars::controller_at(&view, si) else {
            continue;
        };
        if ctl == s.controller() {
            continue;
        }
        let obj = ObjRef {
            slot,
            incarnation: s.incarnation,
        };
        insert_sorted(rows, &mut n, (obj.to_u32(), ctl));
    }
    n
}

/// Keeps up to `ROWS` hits in ascending slot order (matching the
/// `0..slot_high` scan even when more than `ROWS` permanents change).
fn insert_sorted(rows: &mut [(u32, u8); ROWS], n: &mut usize, item: (u32, u8)) {
    let slot = item.0 as u16;
    if *n == ROWS && rows.last().is_some_and(|&(o, _)| slot >= o as u16) {
        return;
    }
    let mut i = if *n < ROWS {
        let end = *n;
        *n += 1;
        end
    } else {
        ROWS - 1
    };
    while let Some(prev) = i.checked_sub(1).and_then(|j| rows.get(j).copied()) {
        if prev.0 as u16 <= slot {
            break;
        }
        if let Some(dst) = rows.get_mut(i) {
            *dst = prev;
        }
        i -= 1;
    }
    if let Some(dst) = rows.get_mut(i) {
        *dst = item;
    }
}
