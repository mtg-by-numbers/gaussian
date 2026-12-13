//! The edits the whole-seat test makes to a copy of the true store.
//!
//! `plus` is `P+` (`gx-search`'s `tests/fair/seat_root.rs`): each owner's
//! identity units permuted among that owner's slots hidden from the seat
//! (never the order array), the header generator overwritten, every
//! hidden-owner link's value rewritten, every hidden slot's non-public status
//! bits and its bit in every slot bitset of the control stack drawn at random.
//!
//! `known` is the negative control: the seat's own hand cards and its own
//! library cards, their identity units swapped pairwise, a change the seat can
//! see.

use gx_run::pair::game::{N, St};
use gx_state::event::emit::{CHOOSE_KIND, MAX_SETS, RESOLVE_KIND, choose_pick, frame, set_tail};
use gx_state::rng::Xoshiro256;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::play::store::S;
use gx_state::zone;
use gx_view::seat_view::{self, PUBLIC_STATUS};

/// Every status bit a slot can hold (bits 0 to 12) that a seat that does not
/// know the object never sees.
const PRIVATE: u16 = 0x1FFF & !PUBLIC_STATUS;

fn hidden(s: &Slot, seat: u8) -> bool {
    seat_view::hidden(s, seat, N)
}

type Unit = (u16, u8, u32, u8, u16);

/// The identity unit of a slot: what a redeal deals and nothing else.
fn unit(s: &Slot) -> Unit {
    (s.card, s.face, s.base, s.cmdr, s.origin)
}

fn set_unit(s: &mut Slot, u: Unit) {
    (s.card, s.face, s.base, s.cmdr, s.origin) = u;
}

/// The byte ranges of the control stack's slot bitsets: each `Choose` frame's
/// picks (and candidates, for a framed kind) of an object kind, and each
/// `Resolve` frame's set registers; the walk of `seat_view::redact_frames`.
fn slot_sets(g: &St) -> Vec<(usize, usize)> {
    let (f, c) = (&g.frames, &g.control);
    let used = usize::from(c.used).min(f.len());
    let mut at = usize::from(c.top);
    let mut out = Vec::new();
    for _ in 0..c.depth {
        let Some(&[kind, _, s0, s1, _, _, b0, b1]) = f.get(at..at + frame::HEADER) else {
            break;
        };
        let size = usize::from(u16::from_le_bytes([s0, s1]));
        let end = at + size;
        if size < frame::HEADER || end > used {
            break;
        }
        let (from, bytes, count) = if kind == CHOOSE_KIND && size >= FrameChoose::SIZE {
            let k = f[at + core::mem::offset_of!(FrameChoose, ckind)] & 0x0f;
            let n = 1 + usize::from(choose_pick::FRAMED_KINDS >> k & 1);
            let object = choose_pick::OBJECT_KINDS >> k & 1 != 0;
            let bytes = S.div_ceil(8).next_multiple_of(8);
            (at + FrameChoose::SIZE, bytes, if object { n } else { 0 })
        } else if kind == RESOLVE_KIND && size > FrameResolve::SIZE {
            let t = at + FrameResolve::SIZE;
            let k = usize::from(f[t + set_tail::K]).min(MAX_SETS);
            (t + set_tail::SETS, S / 8, k)
        } else {
            (0, 0, 0)
        };
        if from + count * bytes <= end {
            out.extend((0..count).map(|j| (from + j * bytes, bytes)));
        }
        let below = u16::from_le_bytes([b0, b1]);
        if below == frame::NONE_BELOW {
            break;
        }
        at = usize::from(below);
    }
    out
}

/// `P+` of `p` in place, for `seat` and permutation seed `k`.
pub fn plus(p: &mut St, seat: u8, k: u64) {
    let mut rng = Xoshiro256::from_seed(0x9e37_79b9 ^ k);
    for t in 0..N {
        let at: Vec<usize> = (0..p.slots.len())
            .filter(|&i| usize::from(p.slots[i].owner()) == t && hidden(&p.slots[i], seat))
            .collect();
        let units: Vec<Unit> = at.iter().map(|&i| unit(&p.slots[i])).collect();
        let mut pick: Vec<usize> = (0..at.len()).collect();
        for i in (1..pick.len()).rev() {
            let j = rng.below(i as u32 + 1) as usize;
            pick.swap(i, j);
        }
        for (&i, &from) in at.iter().zip(&pick) {
            set_unit(&mut p.slots[i], units[from]);
        }
    }
    p.set_rng(&Xoshiro256::from_seed(0x51ed_270b ^ k));
    for l in p.links.iter_mut() {
        let owner = usize::from(l.owner as u16);
        if l.owner != 0 && hidden(&p.slots[owner], seat) {
            l.value = l.value.wrapping_add(7 + k as u16);
        }
    }
    let mut rng = Xoshiro256::from_seed(0x5ea7_9001 ^ k);
    for s in p.slots.iter_mut().filter(|s| hidden(s, seat)) {
        s.status = (s.status & PUBLIC_STATUS) | (rng.below(1 << 13) as u16 & PRIVATE);
    }
    for (from, bytes) in slot_sets(p) {
        for i in (0..S.min(bytes * 8)).filter(|&i| hidden(&p.slots[i], seat)) {
            let b = &mut p.frames[from + i / 8];
            *b = (*b & !(1 << (i % 8))) | ((rng.below(2) as u8) << (i % 8));
        }
    }
}

/// The negative control in place: `seat`'s hand and library units swapped
/// pairwise.
pub fn known(p: &mut St, seat: u8) {
    let at =
        |z: u8, p: &St| -> Vec<usize> { p.zone_slots(z).iter().map(|&s| usize::from(s)).collect() };
    let hand = at(zone::hand(usize::from(seat)), p);
    let lib = at(zone::library(usize::from(seat)), p);
    for (&a, &b) in hand.iter().zip(lib.iter()) {
        let (ua, ub) = (unit(&p.slots[a]), unit(&p.slots[b]));
        set_unit(&mut p.slots[a], ub);
        set_unit(&mut p.slots[b], ua);
    }
}
