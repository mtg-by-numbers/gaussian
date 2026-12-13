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
//! [`Leaf::Played`] (`Config::leaf`) counts each battlefield object at
//! [`PLAYED_W`] instead of `1`, so a card on the battlefield is never worth
//! less than the card in hand it came from: playing it never lowers its
//! seat's score; and it adds [`MANA_W`] for each of the seat's mana sources
//! (at most [`MANA_CAP`]), so a land played is worth more than one point over
//! the land in hand (C38a, the default since the leaf-mana flip).
//! [`Leaf::Plain`] is the formula above, bit for bit.
//!
//! The score is written as seven per-seat [`Signals`] (life, cards in hand,
//! permanents, their power and toughness, commander damage, spell cards on
//! the stack, and mana sources; the stack is weighed 0 by both named leaves,
//! mana sources [`MANA_W`] by the played one and 0 by the plain one)
//! and a row of
//! [`Weights`] ([`mix`]), so a formula is a weight row: [`Weights::PLAIN`] and
//! [`Weights::PLAYED`] are the two above, and [`Leaf::Weighted`] is any other
//! row, for an experiment arm (LEAF-1). [`Leaf::Mix`] is the searcher's
//! evaluator ([`crate::eval`]): the same signals read through the searching
//! seat's view of the world.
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
use gx_core::control::activate::MAX_ABILITIES;
use gx_prog::subtype_kinds::ty;
use gx_state::event::verify::TAIL_OWED;
use gx_state::play::scratch::Scratch;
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
/// The most mana sources [`Signals::mana`] counts for one seat (C38a).
pub const MANA_CAP: i64 = 10;
/// Weight of one mana source under [`Leaf::Played`] (C38a; `leaf_mana`'s
/// default since the leaf-mana flip), chosen among 2, 3, 4 and 6 by
/// `search-tree-25`'s win share against three `hbot` seats.
pub const MANA_W: i64 = 3;
/// `TABLE[r] = round(POT x 2^(-r / TEMP))` for `r` in `0..TEMP`.
pub const TABLE: [i64; TEMP as usize] = [
    65_536, 62_757, 60_097, 57_549, 55_109, 52_773, 50_535, 48_393, 46_341, 44_376, 42_495, 40_693,
    38_968, 37_316, 35_734, 34_219,
];

/// The weight of each of the leaf's per-seat signals (LEAF-1): a seat's
/// score is their weighted sum ([`mix`]). [`Weights::PLAIN`] and
/// [`Weights::PLAYED`] are the two formulas above, bit for bit; any other row
/// is an arm ([`Leaf::Weighted`]), never a default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weights {
    /// Life, never below 0.
    pub life: i16,
    /// Cards in hand.
    pub hand: i16,
    /// Battlefield objects the seat controls, a count.
    pub permanents: i16,
    /// The sum of `max(P, 0) + max(T, 0)` over those objects.
    pub stats: i16,
    /// The largest commander damage from any one commander (CR 903.10a).
    pub commander: i16,
    /// Spell cards on the stack the seat controls (CR 601.2a): a card that
    /// left its hand and has not resolved. 0 in both named leaves (LEAF-3).
    pub stack: i16,
    /// Mana sources the seat controls ([`Signals::mana`], C38a): [`MANA_W`]
    /// in [`Weights::PLAYED`], 0 in the other named rows; any other weight is
    /// an arm (`leaf_mana`).
    pub mana: i16,
}

impl Weights {
    /// [`Leaf::Plain`]: a permanent counts 1.
    pub const PLAIN: Weights = Weights {
        life: 1,
        hand: 2,
        permanents: 1,
        stats: 1,
        commander: -2,
        stack: 0,
        mana: 0,
    };
    /// [`Leaf::Played`]: a permanent counts [`PLAYED_W`] and a mana source
    /// [`MANA_W`].
    pub const PLAYED: Weights = Weights {
        permanents: PLAYED_W as i16,
        mana: MANA_W as i16,
        ..Weights::PLAIN
    };
    /// The row `1.2.3.1.-2` with a spell on the stack counted as the card in
    /// hand it was ([`HAND_W`]), so casting a spell lowers its seat's score
    /// only once the spell is gone with nothing to show for it
    /// (`-w1.2.3.1.2.2`). An arm, never a default (LEAF-3); its mana weight
    /// is 0, as the arm was measured.
    pub const COUNTED: Weights = Weights {
        permanents: PLAYED_W as i16,
        stack: HAND_W as i16,
        ..Weights::PLAIN
    };
}

/// Which weights score a seat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Leaf {
    /// Each battlefield object counts `1 + max(P, 0) + max(T, 0)` (the
    /// earlier formula): [`Weights::PLAIN`].
    #[default]
    Plain,
    /// Each battlefield object counts `PLAYED_W + max(P, 0) + max(T, 0)`:
    /// [`Weights::PLAYED`].
    Played,
    /// Any other row: an experiment arm.
    Weighted(Weights),
    /// The searcher's evaluator (`gx_search::eval`, `leaf = "mix"`): its
    /// signals read through the searching seat's view of the world. The
    /// default evaluator is [`Leaf::Played`] bit for bit, and a read with no
    /// evaluator ([`value_with`]) scores it so.
    Mix,
}

impl Leaf {
    /// The weights this leaf mixes by.
    pub const fn weights(self) -> Weights {
        match self {
            Leaf::Plain => Weights::PLAIN,
            Leaf::Played | Leaf::Mix => Weights::PLAYED,
            Leaf::Weighted(w) => w,
        }
    }
}

/// The leaf's signals, one value per absolute seat each: what [`mix`]
/// weighs. A signal is a plain count read off the position; it knows nothing
/// of the weights or of the other seats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Signals {
    /// `max(life, 0)`.
    pub life: [i64; SEATS],
    /// Cards in hand.
    pub hand: [i64; SEATS],
    /// Battlefield objects whose `chars` controller is the seat.
    pub permanents: [i64; SEATS],
    /// The sum of `max(P, 0) + max(T, 0)` over those objects.
    pub stats: [i64; SEATS],
    /// The largest commander damage from any one commander.
    pub commander: [i64; SEATS],
    /// Spell cards on the stack whose `chars` controller is the seat.
    pub stack: [i64; SEATS],
    /// Mana sources among those battlefield objects ([`mana_source`]), at
    /// most [`MANA_CAP`]: what the seat can make next turn, tapped or not.
    /// Read only when its weight is not 0 ([`value_with`]); [`signals`]
    /// always reads it.
    pub mana: [i64; SEATS],
}

/// Each seat's score: the signals' weighted sum.
pub fn mix(s: &Signals, w: Weights) -> [i64; SEATS] {
    core::array::from_fn(|i| {
        i64::from(w.life) * s.life[i]
            + i64::from(w.hand) * s.hand[i]
            + i64::from(w.permanents) * s.permanents[i]
            + i64::from(w.stats) * s.stats[i]
            + i64::from(w.commander) * s.commander[i]
            + i64::from(w.stack) * s.stack[i]
            + i64::from(w.mana) * s.mana[i]
    })
}

/// A battlefield object is a mana source (C38a): a land after layer 4 (its
/// mana abilities, intrinsic or printed, CR 305.6, 305.7, 605.1a), or a
/// face-up object whose card's main face prints a mana ability (CR 605.1a; a
/// face-down permanent has no abilities, CR 708.2). `types` is the `chars`
/// card-type word, `status` the slot's status bits. The printed face is read
/// as `SeatView::facts_of` reads it (face 0); an ability granted or removed
/// by an effect is not seen.
pub fn mana_source(program: &dyn Program, card: u16, types: u16, status: u16) -> bool {
    if types & ty::LAND != 0 {
        return true;
    }
    if card == 0 || status & zone::status::FACE_DOWN != 0 {
        return false;
    }
    (0..MAX_ABILITIES)
        .map_while(|i| program.ability(card, 0, i))
        .any(|a| a.mana)
}

/// The `chars` signature's status bit of a card (02-signature `status`).
const CARD_BIT: u16 = 1 << 13;

/// Every seat in the game as a bit mask: the header's `n_seats`, clamped to
/// `SEATS` (`SEATS` while `n_seats == 0`, matching `Ctx::seats` and
/// `Board::seats`).
pub(crate) fn all(g: &St) -> u8 {
    let n = usize::from(
        g.header
            .seat_fields
            .get(offset_of!(SeatHeader, n_seats))
            .copied()
            .unwrap_or(0),
    );
    let k = if (1..=SEATS).contains(&n) { n } else { SEATS };
    ((1u16 << k) - 1) as u8
}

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
    let live = live(g);
    if let Some(v) = finished(g, live) {
        return v;
    }
    let w = leaf.weights();
    shares(mix(&read(g, d, program, x, w.mana != 0), w), live)
}

/// The value of a finished game by the rule ([`won`]), `None` while it goes
/// on; `live` is [`live`]'s mask.
pub(crate) fn finished(g: &St, live: u8) -> Option<[i64; SEATS]> {
    let winners = g
        .header
        .seat_fields
        .get(offset_of!(SeatHeader, winners))
        .copied()
        .unwrap_or(0);
    over(g).then(|| won(winners, live, all(g)))
}

/// The signals of the position (`g`, `d`), in one pass over the battlefield
/// and one read per seat.
///
/// A pull error counts no permanent and no spell for any seat (see
/// [`value`]): the battlefield and stack signals are then 0 for every seat
/// alike.
pub fn signals(g: &St, d: &mut Dv, program: &dyn Program, x: &mut Scratch) -> Signals {
    read(g, d, program, x, true)
}

/// [`signals`], with [`Signals::mana`] read only when `mana` asks for it.
fn read(g: &St, d: &mut Dv, program: &dyn Program, x: &mut Scratch, mana: bool) -> Signals {
    let mut out = Signals::default();
    let pulled = chars::pull(g, d, &program, x).is_ok();
    let view = gx_view::derive::Buffer::view(&*d);
    let bf = zone::battlefield(SEATS);
    if pulled {
        for &slot in g.zone_slots(bf) {
            let Some(e) = chars::get(&view, usize::from(slot)) else {
                continue;
            };
            let s = usize::from(e.controller());
            if s >= SEATS {
                continue;
            }
            out.permanents[s] += 1;
            out.stats[s] += i64::from(e.power).max(0) + i64::from(e.toughness).max(0);
            if mana
                && let Some(o) = g.slots.get(usize::from(slot))
                && mana_source(program, o.card, chars::types(&e), o.status)
            {
                out.mana[s] = (out.mana[s] + 1).min(MANA_CAP);
            }
        }
        // A spell card on the stack (the signature's card bit): not an
        // ability, which was never a card in a hand.
        for &slot in g.zone_slots(zone::stack(SEATS)) {
            let Some(e) = chars::get(&view, usize::from(slot)) else {
                continue;
            };
            let s = usize::from(e.controller());
            if s < SEATS && chars::status(&e) & CARD_BIT != 0 {
                out.stack[s] += 1;
            }
        }
    }
    for s in 0..SEATS {
        out.life[s] = i64::from(g.seats[s].life).max(0);
        out.hand[s] = g.zone_slots(zone::hand(s)).len() as i64;
        out.commander[s] = g
            .cmd_damage
            .get(s)
            .and_then(|cells| cells.iter().copied().max())
            .map_or(0, i64::from);
    }
    out
}

/// The seats still in the game, as a mask (CR 104.2a, 800.4a): the game's
/// seats minus the header's `left` mask.
pub(crate) fn live(g: &St) -> u8 {
    let left = g
        .header
        .seat_fields
        .get(offset_of!(SeatHeader, left))
        .copied()
        .unwrap_or(0);
    all(g) & !left
}

/// The game is over: `Ctx::game_over`'s own test (04), read from the header
/// so the leaf needs no live context.
pub(crate) fn over(g: &St) -> bool {
    let flags = g
        .header
        .seat_fields
        .get(offset_of!(SeatHeader, flags))
        .copied()
        .unwrap_or(0);
    flags & GAME_OVER_FLAG != 0 || (live(g).count_ones() <= 1 && (flags & TAIL_OWED) == 0)
}

/// The pot split among `winners` (CR 104.2a), among the live seats when no
/// winner is marked, which the header's empty winners mask means on a draw
/// (CR 104.4a), and among every in-game seat when everyone left at once
/// (D-SEARCH9: a draw scores no seat 0). A seat that left scores nothing
/// (CR 800.4a).
fn won(winners: u8, live: u8, all: u8) -> [i64; SEATS] {
    let side = match (winners & live, live) {
        (0, 0) => all,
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
