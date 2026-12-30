//! `judge::signals`: every registered evaluator signal, per seat, at each
//! judged candidate after a settle (regret R2): the rows a mixer is fitted to
//! (R3).
//!
//! Design: module map row `gx-run` in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map); the
//! evaluator is `gx_search::eval`'s (blog 25). Report-only.
//!
//! A candidate is applied to a copy of the position redealt from the answering
//! seat's information set (no hidden-card leakage), and the judge's playout
//! policy answers on until the stack is empty, the game ends or
//! [`SETTLE_CAP`] decisions pass: the search's default leaf settle
//! (`Settle::Stack`, `Config::DEFAULT.settle_cap`), played by the judge's
//! policy. There every registered signal ([`Signal::ALL`], weight-0 ones
//! too) is read through the answering seat's view, as
//! `gx_search::eval::Evaluator::value` reads them, and written per absolute
//! seat, with the seats still in and the default evaluator's value. [`refit`]
//! mixes a row under any weights with the evaluator's own mixer and
//! normaliser, so the default row gives the leaf's value back bit for bit.

use core::mem::offset_of;

use gx_encode::SeatView;
use gx_encode::view::Board;
use gx_policy::seed;
use gx_search::determinise::{Redeal, draw_answers};
use gx_search::eval::{COUNT, Evaluator, Mixer, Normalise, Signal, signals};
use gx_search::sim::{Config, SEATS};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer as _;

use super::doc::{J, arr, col, count, opt};
use super::{Playouts, seats};
use crate::pair::game::{Live, N, Tables};

/// Decisions a settle answers at most: the search's default leaf settle.
pub const SETTLE_CAP: u32 = Config::DEFAULT.settle_cap;

/// The chance stream for redealing hidden cards before a signal settle.
const SIGNAL_WORLD: u64 = u64::from_be_bytes(*b"sigworld");

/// One candidate's signals, after its settle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sig {
    /// The game is over there: its value is the rule's (CR 104.2a), which
    /// no weight changes.
    pub over: bool,
    /// The seats still in, a bit per absolute seat (CR 800.4a).
    pub live: u8,
    /// Decisions the settle answered.
    pub settled: u32,
    /// Each registered signal, in [`Signal::ALL`] order, per absolute seat.
    pub x: [[i64; SEATS]; COUNT],
    /// The default evaluator's value for the answering seat, of the pot.
    pub leaf: i64,
}

/// The registered signals' names, in [`Sig::x`] order.
pub fn names() -> [&'static str; COUNT] {
    Signal::ALL.map(Signal::name)
}

/// Candidate `i` at `live`, redealt from the answering seat's information set
/// and settled by `p.policy` for game `seed`, read.
pub fn after(t: &Tables, seed: u64, live: &Live, i: u16, p: &Playouts<'_>) -> Sig {
    let seat = live.dec.answerer;
    let mut c = live.fork();
    let ws = seed::stream(seed::child(seed, SIGNAL_WORLD), live.decisions, 0);
    let mut redeal = Redeal::new();
    if redeal
        .world(&live.g, &live.d, &mut c.g, &mut c.d, seat, ws)
        .is_err()
    {
        c = live.fork();
    } else if redeal.has_secrets() {
        draw_answers(&mut c.g, &t.book, seat, ws);
    }
    let mut settled = 0u32;
    if matches!(c.apply(t, i), Ok(true))
        && let Ok(mut pols) = seats(p.policy, t, seed)
    {
        while settled < SETTLE_CAP && !c.g.zone_slots(zone::stack(N)).is_empty() {
            let codes = c.codes(t);
            if codes.is_empty() {
                break;
            }
            let s = usize::from(c.dec.answerer);
            let k = c.ask(t, seed, &mut *pols[s], &codes);
            settled += 1;
            if !matches!(c.apply(t, k), Ok(true)) {
                break;
            }
        }
    }
    at(t, &mut c, seat, settled)
}

/// The signals of `c` through `seat`'s view, and the default leaf there.
fn at(t: &Tables, c: &mut Live, seat: u8, settled: u32) -> Sig {
    let program: &dyn Program = &t.book;
    let mut x = Box::new(Scratch::ZERO);
    let leaf = Evaluator::default().value(&mut c.g, &mut c.d, program, &mut x, seat);
    let current = chars::pull(&*c.g, &mut *c.d, &program, &mut *x).is_ok();
    let view = current.then(|| c.d.view());
    let v = SeatView::new(Board::new(&mut *c.g, view), seat);
    let on = Signal::ALL.iter().fold(0, |m, s| m | s.bit());
    let rel = signals::read(&v, program, current, on);
    let mut abs = [[0i64; SEATS]; COUNT];
    for (a, r) in abs.iter_mut().zip(&rel) {
        for (k, &val) in r.iter().enumerate().take(v.seats().min(SEATS)) {
            if let Some(s) = a.get_mut(usize::from(v.abs(k as u8))) {
                *s = val;
            }
        }
    }
    let n = usize::from(
        c.g.header
            .seat_fields
            .get(offset_of!(SeatHeader, n_seats))
            .copied()
            .unwrap_or(0),
    );
    let all = ((1u16 << if (1..=SEATS).contains(&n) { n } else { SEATS }) - 1) as u8;
    let left = c.played().left;
    Sig {
        over: c.over,
        live: all & !left,
        settled,
        x: abs,
        leaf: leaf[usize::from(seat)],
    }
}

/// `s`'s value for `seat` under weights `w` (one per [`Signal::ALL`] entry):
/// the evaluator's fixed mixer and shares normaliser over the signals; a
/// finished game keeps the rule's value.
pub fn refit(s: &Sig, seat: u8, w: &[i16; COUNT]) -> i64 {
    if s.over {
        return s.leaf;
    }
    let score = Mixer::Fixed.score(&s.x, w);
    Normalise::Shares.value(score, s.live)[usize::from(seat)]
}

/// A [`Sig`]'s columns in the document, in order; `x` holds one list per
/// signal, each one value per absolute seat.
pub const COLS: [&str; 5] = ["over", "live", "settled", "leaf", "x"];

/// `s` as the document writes it: `[over, live, settled, leaf, [[..], ..]]`.
pub fn write(s: &Sig) -> String {
    let x: Vec<String> =
        s.x.iter()
            .map(|r| {
                let r: Vec<String> = r.iter().map(i64::to_string).collect();
                format!("[{}]", r.join(","))
            })
            .collect();
    format!(
        "[{},{},{},{},[{}]]",
        u8::from(s.over),
        s.live,
        s.settled,
        s.leaf,
        x.join(",")
    )
}

/// A [`Sig`] the document wrote.
pub fn read(j: &J) -> Result<Sig, String> {
    let v = arr(j)?;
    let int = |j: &J| match opt(j)? {
        Some(x) if x.fract() == 0.0 => Ok(x as i64),
        _ => Err(format!("{j:?}: not an integer")),
    };
    let mut x = [[0i64; SEATS]; COUNT];
    let rows = arr(col(v, 4)?)?;
    if rows.len() != COUNT {
        return Err(format!("{} signals, not {COUNT}", rows.len()));
    }
    for (out, r) in x.iter_mut().zip(rows) {
        for (o, val) in out.iter_mut().zip(arr(r)?) {
            *o = int(val)?;
        }
    }
    Ok(Sig {
        over: count(col(v, 0)?)? != 0,
        live: count(col(v, 1)?)? as u8,
        settled: count(col(v, 2)?)? as u32,
        x,
        leaf: int(col(v, 3)?)?,
    })
}
