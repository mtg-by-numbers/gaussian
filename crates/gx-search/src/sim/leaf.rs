//! `gx-search::sim::leaf`: one score per seat, read once where the walk
//! stopped.
//!
//! Two cases, as `playout`'s leaf keeps them: the game is over (the pot goes
//! to the winners, CR 104.2a; a draw splits it among the live seats, CR 104.4a;
//! a seat that left scores nothing, CR 800.4a), or it is not, and each live
//! seat is scored by what it holds and how hurt it is:
//!
//! ```text
//! score(s) = max(life, 0) + 2 x cards in hand + material(s)
//!            - 2 x the largest commander damage from any one commander
//! material(s) = the sum, over battlefield objects whose `chars` controller
//!               is `s`, of 1 + max(power, 0) + max(toughness, 0)
//! ```
//!
//! [`Leaf::Played`] (an arm, `Config::leaf`) counts each battlefield object at
//! [`PLAYED_W`] instead of `1`, so a card on the battlefield is never worth
//! less than the card in hand it came from: playing it never lowers its
//! seat's score. [`Leaf::Plain`] is the formula above, bit for bit.
//!
//! The scores become shares of [`POT`] with an integer softmax in base 2 at
//! temperature [`TEMP`]: `w = TABLE[r] >> k` for a score `k * TEMP + r` below
//! the best one, then `value(s) = POT * w(s) / sum(w)` over the live seats.
//! The arithmetic is integer throughout (no floats outside tests) and the
//! weights are fixed defaults, named in one block below: there is no tuning
//! before a trained leaf exists (lesson A1).
//!
//! Seat symmetry (audit F12) is part of the contract: the value vector moves
//! with the seats' features and never with a seat index.

use core::mem::offset_of;

use gx_core::control::GAME_OVER_FLAG;
use gx_state::event::verify::TAIL_OWED;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::chars;

use crate::determinise::{Dv, St};

use super::SEATS;

// ------------------------------------------------------------ the defaults
//
// One block, one review: the leaf's fixed defaults (A1).

/// The pot a won game is worth (CR 104.2a).
pub const POT: i64 = 65_536;
/// The softmax's temperature in score units: a score one point worse halves
/// the weight after `TEMP` points.
pub const TEMP: i64 = 16;
/// Weight of one card in hand.
pub const HAND_W: i64 = 2;
/// Weight of one battlefield object under [`Leaf::Played`]: a permanent is
/// worth one more than the card in hand it came from, so playing a card never
/// lowers its seat's score.
pub const PLAYED_W: i64 = HAND_W + 1;
/// Weight of one point of commander damage (CR 903.10a).
pub const CMD_W: i64 = 2;
/// The smallest shift `TABLE` answers: a score this many temperatures below
/// the best one has weight 0.
pub const MAX_SHIFT: i64 = 16;
/// `TABLE[r] = round(POT x 2^(-r / TEMP))` for `r` in `0..TEMP`.
pub const TABLE: [i64; TEMP as usize] = [
    65_536, 62_757, 60_097, 57_549, 55_109, 52_773, 50_535, 48_393, 46_341, 44_376, 42_495, 40_693,
    38_968, 37_316, 35_734, 34_219,
];

/// Which formula scores the battlefield.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Leaf {
    /// Each battlefield object counts `1 + max(P, 0) + max(T, 0)` (today).
    #[default]
    Plain,
    /// Each battlefield object counts `PLAYED_W + max(P, 0) + max(T, 0)`.
    Played,
}

/// Every seat of this layout as a bit mask.
const ALL: u8 = ((1u16 << SEATS) - 1) as u8;

/// The weight of a score `d` below the best one: `TABLE[d % TEMP] >> (d /
/// TEMP)`, and `0` once the shift reaches [`MAX_SHIFT`].
pub fn weight(d: i64) -> i64 {
    let d = d.max(0);
    let (r, k) = (d % TEMP, d / TEMP);
    if k >= MAX_SHIFT {
        0
    } else {
        TABLE[r as usize] >> k
    }
}

/// A score vector's shares of [`POT`]: the integer softmax, `0` for a live
/// seat's absence and for a seat that left (`live` is a mask of the seats
/// still in the game).
pub fn shares(score: [i64; SEATS], live: u8) -> [i64; SEATS] {
    let mut v = [0i64; SEATS];
    let mut best: Option<i64> = None;
    for (s, &x) in score.iter().enumerate() {
        if live & (1 << s) != 0 {
            best = Some(best.map_or(x, |b| b.max(x)));
        }
    }
    let Some(best) = best else {
        return v;
    };
    let mut sum = 0i64;
    let mut w = [0i64; SEATS];
    for (s, &x) in score.iter().enumerate() {
        if live & (1 << s) != 0 {
            w[s] = weight(best - x);
            sum += w[s];
        }
    }
    if sum > 0 {
        for (v, &x) in v.iter_mut().zip(w.iter()) {
            *v = POT * x / sum;
        }
    }
    v
}

/// The leaf at the position (`g`, `d`): each absolute seat's share of
/// [`POT`].
///
/// A pull error (a capacity stall, a `Scratch` too small for the walk) counts
/// no material for any seat: the score is then the life, hand and
/// commander-damage part, which reads only the store and reads it the same way
/// for every seat, so a broken view can never favour one.
pub fn value(g: &St, d: &mut Dv, program: &dyn Program, x: &mut Scratch) -> [i64; SEATS] {
    value_with(g, d, program, x, Leaf::Plain)
}

/// [`value`] under the battlefield formula `leaf`.
pub fn value_with(
    g: &St,
    d: &mut Dv,
    program: &dyn Program,
    x: &mut Scratch,
    leaf: Leaf,
) -> [i64; SEATS] {
    let object_w = match leaf {
        Leaf::Plain => 1,
        Leaf::Played => PLAYED_W,
    };
    let at = |o: usize| g.header.seat_fields.get(o).copied().unwrap_or(0);
    let left = at(offset_of!(SeatHeader, left));
    let live = ALL & !left;
    if over(g) {
        return won(at(offset_of!(SeatHeader, winners)), live);
    }
    let pulled = chars::pull(g, d, &program, x).is_ok();
    let view = gx_view::derive::Buffer::view(&*d);
    let bf = zone::battlefield(SEATS);
    let mut material = [0i64; SEATS];
    if pulled {
        for &slot in g.zone_slots(bf) {
            let Some(e) = chars::get(&view, usize::from(slot)) else {
                continue;
            };
            let s = usize::from(e.controller());
            if s >= SEATS {
                continue;
            }
            material[s] += object_w + i64::from(e.power).max(0) + i64::from(e.toughness).max(0);
        }
    }
    let mut score = [0i64; SEATS];
    for (s, sc) in score.iter_mut().enumerate() {
        let hand = g.zone_slots(zone::hand(s)).len() as i64;
        let hurt = g
            .cmd_damage
            .get(s)
            .and_then(|cells| cells.iter().copied().max())
            .map_or(0, i64::from);
        *sc = i64::from(g.seats[s].life).max(0) + HAND_W * hand + material[s] - CMD_W * hurt;
    }
    shares(score, live)
}

/// The seats still in the game, as a mask (CR 800.4a): the header's `left`
/// mask's complement.
pub(crate) fn live(g: &St) -> u8 {
    let left = g
        .header
        .seat_fields
        .get(offset_of!(SeatHeader, left))
        .copied()
        .unwrap_or(0);
    ALL & !left
}

/// The game is over: `Ctx::game_over`'s own test (04), read from the header
/// so the leaf needs no live context.
fn over(g: &St) -> bool {
    let at = |o: usize| g.header.seat_fields.get(o).copied().unwrap_or(0);
    let left = at(offset_of!(SeatHeader, left));
    let flags = at(offset_of!(SeatHeader, flags));
    flags & GAME_OVER_FLAG != 0 || ((ALL & !left).count_ones() <= 1 && (flags & TAIL_OWED) == 0)
}

/// The pot split among `winners` (CR 104.2a), among the live seats when no
/// winner is marked, which the header's empty winners mask means on a draw
/// (CR 104.4a), and among all seats when everyone left at once (D-SEARCH9: a
/// draw scores no seat 0). A seat that left scores nothing (CR 800.4a).
fn won(winners: u8, live: u8) -> [i64; SEATS] {
    let side = match (winners & live, live) {
        (0, 0) => ALL,
        (0, _) => live,
        (w, _) => w,
    };
    let k = i64::from(side.count_ones());
    let mut v = [0i64; SEATS];
    if k > 0 {
        for (s, v) in v.iter_mut().enumerate() {
            if side & (1 << s) != 0 {
                *v = POT / k;
            }
        }
    }
    v
}
