//! `act::lki` capacity (review #1313 item 8; CR 608.2h, 702.33d): past
//! `MAX_SNAPS` snapshots in one batch, `record_pending` and `record_for`
//! report the capacity stall instead of dropping the rest silently.

use super::pending::{PendingSnap, record_pending};
use super::{MAX_SNAPS, SNAP_WORDS, Snap, record_for};
use crate::replace::ReplError;
use gx_state::event::emit::{NO_LKI, TRIG_LKI_WORDS};
use gx_state::event::push_ability;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d08_triggers::Pending;

/// Rows (or stack abilities) awaiting one source: one past `MAX_SNAPS`.
const ROWS: usize = MAX_SNAPS + 1;

const SRC: ObjRef = ObjRef {
    slot: 40,
    incarnation: 1,
};

/// CR 603.3, 608.2h: 25 live pending triggers of one source awaiting LKI.
#[test]
fn record_pending_past_capacity_stalls() {
    let mut pending = [Pending::ZERO; 32];
    for p in pending.iter_mut().take(ROWS) {
        p.source = SRC.to_u32();
        p.source_lki = NO_LKI;
    }
    let free = [!((1u32 << ROWS) - 1)];
    let mut out = [PendingSnap::ZERO; MAX_SNAPS];
    let mut n = 0;
    let res = record_pending(
        &pending,
        &free,
        SRC.to_u32(),
        [0; TRIG_LKI_WORDS + gx_state::facts::WORDS],
        false,
        &mut out,
        &mut n,
    );
    assert_eq!(
        res,
        Err(ReplError::Staging),
        "a 25th snapshot is no silent drop"
    );
    assert_eq!(n, MAX_SNAPS);
}

/// CR 113.7a, 608.2h: 25 activated abilities on the stack awaiting one source.
#[test]
fn record_for_past_capacity_stalls() {
    let mut slots = [Slot::ZERO; ROWS];
    let mut stack = [0u16; ROWS];
    for (i, (s, at)) in slots.iter_mut().zip(stack.iter_mut()).enumerate() {
        s.stack_source = SRC.to_u32();
        s.cast_flags = push_ability::ACTIVATED;
        s.incarnation = 1;
        *at = i as u16;
    }
    let mut snaps = [Snap::ZERO; MAX_SNAPS];
    let mut n = 0;
    let res = record_for(
        &slots,
        &[],
        &stack,
        SRC.to_u32(),
        [0; SNAP_WORDS],
        &mut snaps,
        &mut n,
    );
    assert_eq!(
        res,
        Err(ReplError::Staging),
        "a 25th snapshot is no silent drop"
    );
    assert_eq!(n, MAX_SNAPS);
}
