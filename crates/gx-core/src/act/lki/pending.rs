//! Pre-batch source-LKI snapshots for live pending triggers whose source
//! leaves its zone before `TriggerPut` runs (CR 603.3, 608.2h, 702.33d).

use gx_state::event::emit::{NO_LKI, TRIG_LKI_WORDS, bytes_to_words, lki_to_bytes};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{Lki, Slot};
use gx_state::store::d08_triggers::Pending;
use gx_state::zone;

use super::{MAX_SNAPS, canon_chars, slot_kicks};
use crate::act::ActError;
use crate::replace::ReplError;

/// One pending trigger row whose source is about to leave its zone before
/// `TriggerPut`, paired with its 32-word staged `Lki` image (CR 603.3, 608.2h,
/// 702.33d).
#[derive(Clone, Copy)]
pub(in crate::act) struct PendingSnap {
    row: u16,
    lki_words: [u16; TRIG_LKI_WORDS],
}

impl PendingSnap {
    pub(super) const ZERO: Self = Self {
        row: 0,
        lki_words: [0; TRIG_LKI_WORDS],
    };
}

/// Whether any pending row in `0..pending_len` is currently in use.
#[inline]
pub(super) fn has_pending(pending_len: usize, pending_free: &[u32]) -> bool {
    let full = pending_len / 32;
    if pending_free
        .get(..full)
        .is_some_and(|w| w.iter().any(|&x| x != u32::MAX))
    {
        return true;
    }
    let rem = pending_len % 32;
    rem != 0
        && pending_free
            .get(full)
            .is_some_and(|&x| x != (1u32 << rem) - 1)
}

/// Used row indices of `pending` (`0..len`) from its free bitmask.
pub(super) fn used_pending(pending_free: &[u32], len: usize) -> impl Iterator<Item = usize> + '_ {
    pending_free
        .iter()
        .enumerate()
        .flat_map(|(wi, &w)| {
            let mut m = !w;
            core::iter::from_fn(move || {
                if m == 0 {
                    return None;
                }
                let bit = m.trailing_zeros() as usize;
                m &= m - 1;
                Some(32 * wi + bit)
            })
        })
        .take_while(move |&row| row < len)
}

/// Whether any live pending trigger names `src` and still holds `NO_LKI`.
pub(super) fn pending_awaits_lki(pending: &[Pending], pending_free: &[u32], src: u32) -> bool {
    used_pending(pending_free, pending.len()).any(|row| {
        pending
            .get(row)
            .is_some_and(|p| p.source == src && p.source_lki == NO_LKI)
    })
}

/// Builds the 32-word staged `Lki` image of departing slot `src_si` before
/// `ZoneMove` `ev` runs, with canonical `chars` bytes (CR 603.3, 608.2h,
/// 702.33d).
pub(super) fn pack_pending_lki(
    ev: &Event,
    src_si: u16,
    src_slot: &Slot,
    raw: &[u8],
    host: u32,
    controller: u8,
) -> [u16; TRIG_LKI_WORDS] {
    let mut rec = Lki::ZERO;
    rec.old = ev.a;
    rec.from = src_slot.zone;
    if ev.event_kind() == Some(K::PopStack) {
        rec.to = zone::NONE;
        rec.new_ref = ObjRef::NONE.to_u32();
    } else {
        rec.to = zone::unpack_dest(ev.c()).0;
        rec.new_ref = ObjRef {
            slot: src_si,
            incarnation: zone::next_incarnation(src_slot.incarnation),
        }
        .to_u32();
    }
    rec.bits_owner = src_slot.bits_owner;
    rec.attached = host;
    rec.chars_copy.copy_from_slice(raw);
    canon_chars(&mut rec.chars_copy, slot_kicks(src_slot));
    rec.set_controller(controller);
    let mut lki_words = [0u16; TRIG_LKI_WORDS];
    bytes_to_words(&lki_to_bytes(&rec), &mut lki_words);
    lki_words
}

/// Appends pending-trigger snapshots for every live pending row awaiting
/// source LKI for moving object `src`; past `MAX_SNAPS` it is a capacity
/// stall ([`ReplError::Staging`]), never a silent drop.
pub(super) fn record_pending(
    pending: &[Pending],
    pending_free: &[u32],
    src: u32,
    lki_words: [u16; TRIG_LKI_WORDS],
    out: &mut [PendingSnap; MAX_SNAPS],
    n: &mut usize,
) -> Result<(), ReplError> {
    for row in used_pending(pending_free, pending.len()) {
        if !pending
            .get(row)
            .is_some_and(|p| p.source == src && p.source_lki == NO_LKI)
        {
            continue;
        }
        let row_u16 = row as u16;
        if out
            .get(..*n)
            .is_some_and(|s| s.iter().any(|x| x.row == row_u16))
        {
            continue;
        }
        let dst = out.get_mut(*n).ok_or(ReplError::Staging)?;
        *dst = PendingSnap {
            row: row_u16,
            lki_words,
        };
        *n += 1;
    }
    Ok(())
}

/// Emits `PendingLki` for every captured pending-trigger snapshot inside the
/// batch's undo guard, before the batch's `ZoneMove` rows run.
pub(super) fn emit_pending_snaps<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pending: &[PendingSnap],
    batch: u16,
) -> Result<(), ActError> {
    for ps in pending {
        let ev = Event::new(K::PendingLki, batch).with_c(u32::from(ps.row));
        emit::<J, L, G>(g, d, log, &ev, &ps.lki_words)
            .map_err(|err| ActError::Emit { row: 0, err })?;
    }
    Ok(())
}
