//! `gx-core::control::choose::cands`: which slots a `Choose` frame may still offer.
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md). Split out of
//! `choose.rs` (a pure move, #2739).

use gx_state::event::EmitStore;
use gx_state::zone::{self, status};

use super::{SET, chosen, damage, flow, library, modal, name, object, option, pay, player, set};
use super::{byte, kind, mixed, rule, set_bytes, slots};
use gx_view::chars;
use gx_view::derive::View;

/// Whether slot `i` is in the pick set of the frame at `at`.
pub(crate) fn picked_slot<G: EmitStore>(g: &mut G, at: usize, i: usize) -> bool {
    byte(g, at + SET + i / 8) & (1 << (i % 8)) != 0
}

/// The first slot from `from` on in the pick set of the frame at `at`. A set holds few picks of many slots, so a
/// delivery reads it a byte at a time.
pub(super) fn next_picked<G: EmitStore>(g: &mut G, at: usize, from: usize) -> Option<usize> {
    next_in(g, at + SET, from)
}

/// The first slot from `from` on in the candidate set of the frame at `at`, of a kind that keeps one
/// ([`framed`]). Every test of such a kind's candidates asks for this bit first ([`marked`]), so a walk
/// over the set's bits meets each candidate, in the order of a walk over the slots.
pub(super) fn next_marked<G: EmitStore>(g: &mut G, at: usize, from: usize) -> Option<usize> {
    let s = slots(g);
    next_in(g, at + SET + set_bytes(s), from)
}

/// The first slot from `from` on in the slot set at `base`; out of line, so that the scan keeps its registers
/// whatever its callers do.
#[inline(never)]
fn next_in<G: EmitStore>(g: &mut G, base: usize, from: usize) -> Option<usize> {
    let r = g.regions();
    let set = r.frames.get(base..)?.get(..r.slots.len() / 8)?;
    let (mut b, mut mask) = (from / 8, 0xFFu8 << (from % 8));
    loop {
        let bits = *set.get(b)? & mask;
        if bits != 0 {
            return Some(b * 8 + bits.trailing_zeros() as usize);
        }
        (b, mask) = (b + 1, 0xFF);
    }
}

/// Whether slot `i` is a candidate of `k` for `seat`: in its hand, or a
/// permanent it controls that is phased in (CR 702.26b). The controller is
/// layer 2's, from `chars` (`v`, pulled by the caller; D12, CR 613.1b).
/// A `LIBRARY` choice has its own test ([`open`]): its
/// candidate set is in the frame.
#[inline(always)]
fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, k: u8, seat: u8, i: usize) -> bool {
    if k > kind::YES_NO {
        return family!(k, m => m::candidate(g, v, seat, i), false);
    }
    let r = g.regions();
    let Some(s) = r.slots.get(i) else {
        return false;
    };
    match k {
        kind::HAND => s.zone == zone::hand(seat as usize) && !zone::no_card(s, r.n),
        kind::PERMANENT => {
            s.zone == zone::battlefield(r.n)
                && s.status & status::PHASED_OUT == 0
                && chars::controller_at(v, i) == Some(seat)
        }
        _ => false,
    }
}

/// A candidate not yet picked.
// Asked of every slot of a listing: out of line it costs a call a slot.
#[inline(always)]
pub(super) fn open<G: EmitStore>(
    g: &mut G,
    v: &View<'_>,
    at: usize,
    k: u8,
    seat: u8,
    i: usize,
) -> bool {
    candidate(g, v, k, seat, i) && !picked_slot(g, at, i)
}

/// Whether kind `k` keeps a second bitset, its candidates, marked when the
/// choice is posed (`LIBRARY`, `OBJECT`, `SET`).
pub(super) const fn framed(k: u8) -> bool {
    k == kind::LIBRARY || k == kind::OBJECT || k == kind::SET
}

/// What a `Choose` frame of kind `k` keeps after its record: whether its picks
/// are objects (not answers), and whether it has a candidate set. A seat blob's
/// redaction (`gx_state::event::emit::choose_pick`) is pinned to this.
pub fn pick_shape(k: u8) -> (bool, bool) {
    (!answers(k), framed(k))
}

/// A marked candidate of kind `k` (`framed`) not yet picked: the frame's own
/// candidate set. The per-slot loops choose between this and [`open`] once,
/// before the loop, so the hand and permanent choices pay nothing for it.
// Asked of every slot of a listing: out of line it costs a call a slot.
#[inline(always)]
pub(super) fn open_marked<G: EmitStore>(
    g: &mut G,
    v: &View<'_>,
    at: usize,
    k: u8,
    seat: u8,
    i: usize,
) -> bool {
    marked(g, v, at, k, seat, i) && !picked_slot(g, at, i)
}

/// Whether slot `i` is in the candidate set of the frame at `at`, picked or not.
#[inline(always)]
pub(super) fn marked<G: EmitStore>(
    g: &mut G,
    v: &View<'_>,
    at: usize,
    k: u8,
    seat: u8,
    i: usize,
) -> bool {
    if k == kind::LIBRARY {
        library::member(g, v, at, seat, i)
    } else if k == kind::SET {
        set::member(g, at, i) && rule::fits(g, v, at, i)
    } else {
        object::member(g, v, at, seat, i)
    }
}

/// [`open`] or [`open_marked`] by the kind, for a single slot.
pub(super) fn open_one<G: EmitStore>(
    g: &mut G,
    v: &View<'_>,
    at: usize,
    k: u8,
    seat: u8,
    i: usize,
) -> bool {
    if framed(k) {
        open_marked(g, v, at, k, seat, i)
    } else {
        open(g, v, at, k, seat, i)
    }
}

/// Whether kind `k`'s picks are answers (yes or no, a seat, an index) rather
/// than objects: `YES_NO`, or a family kind whose file says so.
pub(super) fn answers(k: u8) -> bool {
    k == kind::YES_NO || family!(k, m => m::ANSWERS, false)
}

/// Whether the seat has anything left to choose.
pub(super) fn any_left<G: EmitStore>(g: &mut G, v: &View<'_>, at: usize, k: u8, seat: u8) -> bool {
    // An answer is no object; whether one is left is `choose::answers_left`'s to say.
    if answers(k) {
        return true;
    }
    if framed(k) {
        let mut from = 0;
        while let Some(i) = next_marked(g, at, from) {
            if open_marked(g, v, at, k, seat, i) {
                return true;
            }
            from = i + 1;
        }
        return mixed::seat_left(g, at);
    }
    if k == kind::HAND {
        return hand_left(g, v, at, seat);
    }
    (0..slots(g)).any(|i| open(g, v, at, k, seat, i))
}

/// [`any_left`] of a choice from the seat's hand: only its cards are looked at.
fn hand_left<G: EmitStore>(g: &mut G, v: &View<'_>, at: usize, seat: u8) -> bool {
    for j in 0.. {
        let r = g.regions();
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        let Some(&i) = hand.get(j) else { break };
        if open(g, v, at, kind::HAND, seat, usize::from(i)) {
            return true;
        }
    }
    false
}
