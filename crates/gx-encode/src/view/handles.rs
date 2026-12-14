//! CR 400.7 per-viewer opaque handles ([`ViewerHandles`], [`SeatView::handle`]).
//!
//! Design: [12-state-blob.md](../../../../docs/hld/12-state-blob.md) ("Redact"),
//! [01-store-identity-zones.md](../../../../docs/hld/01-store-identity-zones.md) (D5).

use super::{MAX_SEATS, Place, SeatView};

const K0: u64 = 0x9e37_79b9_7f4a_7c15;
const K1: u64 = 0xbf58_476d_1ce4_e5b9;
const K2: u64 = 0x94d0_49bb_1331_11eb;
const SEAT_DOMAIN: u64 = 0x6a09_e667_bb67_ae85;

#[inline]
const fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(K1);
    z = (z ^ (z >> 27)).wrapping_mul(K2);
    z ^ (z >> 31)
}

/// Per-viewer keyed handle state for CR 400.7 object identity (`Copy`, zero alloc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewerHandles {
    secret: u64,
    shuffle_epochs: [u32; MAX_SEATS],
}

impl ViewerHandles {
    /// Derives a viewer-specific secret for `seat` from `game_secret`.
    pub const fn new(game_secret: u64, seat: u8) -> Self {
        Self {
            secret: mix64(game_secret ^ SEAT_DOMAIN ^ (seat as u64).wrapping_mul(K0)),
            shuffle_epochs: [0; MAX_SEATS],
        }
    }

    /// Bumps the hidden-zone shuffle epoch for `seat`.
    pub fn on_shuffle(&mut self, seat: u8) {
        if let Some(ep) = self.shuffle_epochs.get_mut(usize::from(seat)) {
            *ep = ep.wrapping_add(1);
        }
    }

    /// Current hidden-zone shuffle epoch for `seat` (0 if out of range).
    pub const fn shuffle_epoch(&self, seat: u8) -> u32 {
        let i = seat as usize;
        if i < MAX_SEATS {
            self.shuffle_epochs[i]
        } else {
            0
        }
    }

    #[inline]
    pub(super) const fn derive(&self, slot: u16, incarnation: u16, zone_epoch: u32) -> u64 {
        let p = (slot as u64) | ((incarnation as u64) << 16) | ((zone_epoch as u64) << 32);
        let a = mix64(self.secret ^ p.wrapping_mul(K0));
        let h = mix64(a ^ self.secret.rotate_left(29) ^ p);
        if h == 0 { K0 } else { h }
    }
}

impl SeatView<'_> {
    /// CR 400.7 per-viewer opaque handle for listed position `at`, or `None` if
    /// out of range. Maps `at` to `(slot, incarnation)` strictly inside the view
    /// without exposing raw slots. Stable across turns/list shifts in the same
    /// zone; rotates on `ZoneMove` and, for hidden zones, on `on_shuffle`. Zero alloc.
    pub fn handle(&self, handles: &ViewerHandles, at: u16) -> Option<u64> {
        let offs = self.offs();
        let (i, l) = self
            .zones()
            .enumerate()
            .find(|&(i, _)| offs[i] <= at && at < offs[i + 1])?;
        let slot = *self.b.zone(l.zone).get(usize::from(at - offs[i]))?;
        let s = self.b.slots.get(usize::from(slot))?;
        let epoch = match l.place {
            Place::Hand | Place::Library => {
                handles.shuffle_epoch(l.zone_seat.map_or(self.seat, |r| self.abs(r)))
            }
            _ => 0,
        };
        Some(handles.derive(slot, s.incarnation, epoch))
    }
}
