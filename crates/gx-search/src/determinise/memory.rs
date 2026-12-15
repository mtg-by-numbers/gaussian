//! Edge observation memory ([`ObservationMemory`] / [`BeliefPins`]):
//! fixed-capacity, zero-allocation belief constraints for [`super::Redeal`].
//!
//! Design: [12-state-blob.md](../../../../docs/hld/12-state-blob.md) ("Redact").

use super::deal::OWNERS;
use gx_state::play::store as lay;
use gx_state::rng::Xoshiro256;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

/// Max distinct revealed card IDs tracked per opponent hand.
pub const MAX_HAND_PINS: usize = 16;
/// Max known positions tracked from the top of each library.
pub const MAX_LIB_TOP: usize = 8;
/// Max known positions tracked from the bottom of each library.
pub const MAX_LIB_BOTTOM: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SeatMemory {
    hand: [(u16, u8); MAX_HAND_PINS],
    hand_len: u8,
    lib_top: [u16; MAX_LIB_TOP],
    lib_bottom: [u16; MAX_LIB_BOTTOM],
}

impl SeatMemory {
    fn has_pins(&self) -> bool {
        self.hand_len > 0 || self.lib_top.iter().chain(&self.lib_bottom).any(|&c| c != 0)
    }

    fn apply_lib(&self, u: &mut [u128], slots: &[u16], lib: &[u16], lk: &mut [bool]) {
        let mut pin = |idx: Option<usize>, card: u16| {
            if let Some(&t) = idx.and_then(|i| lib.get(i))
                && card != 0
                && let Some(pos) = slots.iter().position(|&s| s == t)
                && !lk[pos]
                && let Some(j) = find_unlocked(u, lk, card)
            {
                u.swap(pos, j);
                lk[pos] = true;
            }
        };
        for (off, &c) in self.lib_top.iter().enumerate() {
            pin(Some(off), c);
        }
        for (off, &c) in self.lib_bottom.iter().enumerate() {
            pin(lib.len().checked_sub(1 + off), c);
        }
    }

    fn apply_hand(&self, u: &mut [u128], hp: &mut [u16], lk: &mut [bool], rng: &mut Xoshiro256) {
        let mut n = hp.len();
        for &(card, count) in &self.hand[..usize::from(self.hand_len)] {
            for _ in 0..count {
                if n == 0 {
                    return;
                }
                let Some(j) = find_unlocked(u, lk, card) else {
                    break;
                };
                let pick = rng.below(n as u32) as usize;
                let dst = usize::from(hp[pick]);
                n -= 1;
                hp.swap(pick, n);
                u.swap(dst, j);
                lk[dst] = true;
            }
        }
    }
}

/// Viewer-side memory of previously observed hidden-zone cards (opponent hand
/// cards and library top/bottom positions). Stack-sized, `Copy`, zero alloc.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObservationMemory {
    seats: [SeatMemory; OWNERS],
}

/// Alias for [`ObservationMemory`] when passed as determinisation constraints.
pub type BeliefPins = ObservationMemory;

impl ObservationMemory {
    /// Empty memory with no active pins.
    pub const fn new() -> Self {
        let e = SeatMemory {
            hand: [(0, 0); MAX_HAND_PINS],
            hand_len: 0,
            lib_top: [0; MAX_LIB_TOP],
            lib_bottom: [0; MAX_LIB_BOTTOM],
        };
        Self { seats: [e; OWNERS] }
    }

    /// Whether no seat has any active pin.
    pub fn is_empty(&self) -> bool {
        !self.seats.iter().any(SeatMemory::has_pins)
    }

    /// Whether `owner` has any active hand or library pin.
    pub fn has_pins(&self, owner: u8) -> bool {
        self.seats
            .get(usize::from(owner))
            .is_some_and(SeatMemory::has_pins)
    }

    /// Records one revealed copy of `card` in `owner`'s hand.
    pub fn observe_hand_card(&mut self, owner: u8, card: u16) {
        let Some(sm) = self.seats.get_mut(usize::from(owner)) else {
            return;
        };
        if card == 0 {
            return;
        }
        let len = usize::from(sm.hand_len);
        if let Some(e) = sm.hand[..len].iter_mut().find(|e| e.0 == card) {
            e.1 = e.1.saturating_add(1);
        } else if len < MAX_HAND_PINS {
            sm.hand[len] = (card, 1);
            sm.hand_len = (len + 1) as u8;
        }
    }

    /// Decrements one remembered copy of `card` in `owner`'s hand when seen leaving.
    pub fn on_card_seen_leaving(&mut self, owner: u8, card: u16) {
        let Some(sm) = self.seats.get_mut(usize::from(owner)) else {
            return;
        };
        let len = usize::from(sm.hand_len);
        let Some(i) = sm.hand[..len].iter().position(|e| e.0 == card) else {
            return;
        };
        sm.hand[i].1 = sm.hand[i].1.saturating_sub(1);
        if sm.hand[i].1 == 0 {
            let last = len - 1;
            sm.hand[i] = sm.hand[last];
            sm.hand[last] = (0, 0);
            sm.hand_len = last as u8;
        }
    }

    /// Records `card` at `offset_from_top` (0 = top) of `owner`'s library.
    pub fn observe_library_top(&mut self, owner: u8, offset_from_top: u8, card: u16) {
        if let Some(sm) = self.seats.get_mut(usize::from(owner))
            && let Some(dst) = sm.lib_top.get_mut(usize::from(offset_from_top))
        {
            *dst = card;
        }
    }

    /// Records `card` at `offset_from_bottom` (0 = bottom) of `owner`'s library.
    pub fn observe_library_bottom(&mut self, owner: u8, offset_from_bottom: u8, card: u16) {
        if let Some(sm) = self.seats.get_mut(usize::from(owner))
            && let Some(dst) = sm.lib_bottom.get_mut(usize::from(offset_from_bottom))
        {
            *dst = card;
        }
    }

    /// Shifts known top-of-library positions for `owner` after one card leaves the top.
    pub fn on_library_draw(&mut self, owner: u8) {
        if let Some(sm) = self.seats.get_mut(usize::from(owner)) {
            sm.lib_top.copy_within(1.., 0);
            sm.lib_top[MAX_LIB_TOP - 1] = 0;
        }
    }

    /// Clears library top/bottom pins for `owner` while keeping hand pins.
    pub fn on_library_shuffle(&mut self, owner: u8) {
        if let Some(sm) = self.seats.get_mut(usize::from(owner)) {
            (sm.lib_top, sm.lib_bottom) = ([0; MAX_LIB_TOP], [0; MAX_LIB_BOTTOM]);
        }
    }

    /// Clears all hidden-zone pins (library and hand) for `owner` on shuffle.
    pub fn on_shuffle(&mut self, owner: u8) {
        if let Some(sm) = self.seats.get_mut(usize::from(owner)) {
            *sm = SeatMemory::default();
        }
    }

    /// Applies active library and hand pins to pre-shuffled `units` for `owner`,
    /// then re-shuffles unlocked slots. Stale/inconsistent pins fall back cleanly.
    pub(super) fn apply_pins(
        &self,
        owner: usize,
        rng: &mut Xoshiro256,
        u: &mut [u128],
        slots: &[u16],
        (lib, store): (&[u16], &[Slot]),
    ) {
        let Some(sm) = self.seats.get(owner) else {
            return;
        };
        let (mut lk, mut hp, mut nh, hz) = ([false; lay::S], [0u16; lay::S], 0, zone::hand(owner));
        sm.apply_lib(u, slots, lib, &mut lk);
        for (i, &s) in slots.iter().enumerate() {
            if !lk[i] && store.get(usize::from(s)).is_some_and(|x| x.zone == hz) {
                hp[nh] = i as u16;
                nh += 1;
            }
        }
        sm.apply_hand(u, &mut hp[..nh], &mut lk, rng);
        let (mut open, mut n) = ([0u16; lay::S], 0);
        for (i, &locked) in lk.iter().enumerate().take(u.len()) {
            if !locked {
                open[n] = i as u16;
                n += 1;
            }
        }
        for k in (1..n).rev() {
            let j = rng.below(k as u32 + 1) as usize;
            u.swap(usize::from(open[k]), usize::from(open[j]));
        }
    }
}

fn find_unlocked(u: &[u128], lk: &[bool], card: u16) -> Option<usize> {
    u.iter()
        .enumerate()
        .position(|(i, &x)| !lk[i] && (x >> 80) as u16 == card)
}
