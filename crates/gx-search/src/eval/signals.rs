//! `gx-search::eval::signals`: the named measurements a leaf is mixed from,
//! each read through the searching seat's view of the world.
//!
//! Design: [blog 25](../../../../docs/blog/25-belief-signals-mixing.md)
//! section 6; module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! A signal is one number per seat, measured on a [`SeatView`]: the seat's
//! public numbers ([`Read::Seat`]), the objects of the battlefield and the
//! stack summed by controller ([`Read::Board`]), or the whole view
//! ([`Read::View`]). It never reads the world's store: a world is one guess at
//! the hidden cards, and a signal that read a dealt card would count the
//! guess as known. The view shows a card the searching seat does not know as
//! card 0, so the fence is the type. A read that asks for the store does not
//! compile:
//!
//! ```compile_fail
//! use gx_search::determinise::St;
//! use gx_search::eval::signals::Read;
//! fn peek(g: &St, out: &mut [i64; 4]) {
//!     out[0] = i64::from(g.seats[0].life);
//! }
//! let _ = Read::View(peek);
//! ```
//!
//! while one over the view does:
//!
//! ```
//! use gx_encode::SeatView;
//! use gx_search::eval::signals::Read;
//! fn turn(v: &SeatView<'_>, out: &mut [i64; 4]) {
//!     out[0] = i64::from(v.turn());
//! }
//! let _ = Read::View(turn);
//! ```
//!
//! The first six signals here ([`PLAYED`]) are the played leaf's
//! (`sim::leaf::Signals`), read through the view instead of the store: with
//! their default weights the evaluator's value is `Leaf::Played`'s bit for bit
//! (`tests/tree/leaf_mix.rs`). [`Signal::Mana`] (C38a) is the played leaf's
//! `mana` signal read through the view, so a weight row with it equals the
//! played leaf's row with the same `mana` weight.

use gx_encode::SeatView;
use gx_encode::view::{Object, Place, SeatFacts};
use gx_state::zone::status;
use gx_view::ce::part::Program;

use crate::sim::SEATS;
use crate::sim::leaf::{MANA_CAP, mana_source};

/// One value per seat, by seat relative to the searching one (0 is the
/// searching seat, then turn order, as [`SeatView::rel`]).
pub type PerSeat = [i64; SEATS];

/// How a signal reads the view.
#[derive(Clone, Copy)]
pub enum Read {
    /// A function of one seat's public numbers, read for every seat.
    Seat(fn(&SeatFacts) -> i64),
    /// Summed over the objects of the battlefield and the stack, into the
    /// relative seat that controls each. Read only when `chars` is current: a
    /// pull error scores no object for any seat, so a broken view favours none.
    Board(fn(&Object) -> i64),
    /// The whole view, written per relative seat.
    View(fn(&SeatView<'_>, &mut PerSeat)),
    /// The whole view and the program's printed card data (the fence holds:
    /// the view names a card only when the seat knows it), written per
    /// relative seat. Read only when `chars` is current, as [`Read::Board`].
    Printed(fn(&SeatView<'_>, &dyn Program, &mut PerSeat)),
}

/// A signal's id: its index in [`REGISTRY`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Signal {
    /// `max(life, 0)`.
    Life,
    /// Cards in hand.
    Hand,
    /// Battlefield objects the seat controls, a count.
    Permanents,
    /// The sum of `max(P, 0) + max(T, 0)` over those objects.
    Stats,
    /// The most commander damage one commander has dealt the seat (CR
    /// 903.10a).
    Commander,
    /// Spell cards on the stack the seat controls (CR 601.2a).
    Stack,
    /// Mana sources the seat controls, tapped or not, at most `MANA_CAP`
    /// (`sim::leaf::mana_source`; C38a).
    Mana,
}

/// Signals registered.
pub const COUNT: usize = 7;

/// The played leaf's signals: the first six ids. A spec that reads none past
/// them hashes as it did before any later signal was registered.
pub const PLAYED: usize = 6;

/// One registered signal: its id, its name in `[seat.eval] signals`, how it
/// reads, and its weight when a seat lists it without `weights`.
pub struct Def {
    pub signal: Signal,
    pub name: &'static str,
    pub read: Read,
    pub weight: i16,
}

/// Every signal, in id order. The default weights are the played leaf's row
/// (`sim::leaf::Weights::PLAYED`).
pub static REGISTRY: [Def; COUNT] = [
    Def {
        signal: Signal::Life,
        name: "life",
        read: Read::Seat(|f| i64::from(f.life).max(0)),
        weight: 1,
    },
    Def {
        signal: Signal::Hand,
        name: "hand",
        read: Read::Seat(|f| i64::from(f.hand)),
        weight: 2,
    },
    Def {
        signal: Signal::Permanents,
        name: "permanents",
        read: Read::Board(|o| i64::from(o.place == Place::Battlefield)),
        weight: 3,
    },
    Def {
        signal: Signal::Stats,
        name: "stats",
        read: Read::Board(stats),
        weight: 1,
    },
    Def {
        signal: Signal::Commander,
        name: "commander",
        read: Read::Seat(|f| i64::from(f.commander_damage)),
        weight: -2,
    },
    Def {
        signal: Signal::Stack,
        name: "stack",
        read: Read::Board(spell),
        weight: 0,
    },
    Def {
        signal: Signal::Mana,
        name: "mana",
        read: Read::Printed(sources),
        weight: 3,
    },
];

impl Signal {
    /// Every signal, in id order.
    pub const ALL: [Signal; COUNT] = [
        Signal::Life,
        Signal::Hand,
        Signal::Permanents,
        Signal::Stats,
        Signal::Commander,
        Signal::Stack,
        Signal::Mana,
    ];

    /// Its registry row.
    pub fn def(self) -> &'static Def {
        &REGISTRY[self as usize]
    }

    /// Its name in `[seat.eval] signals`.
    pub fn name(self) -> &'static str {
        self.def().name
    }

    /// The signal named `name`.
    pub fn of(name: &str) -> Option<Signal> {
        Signal::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Its bit in a signal mask.
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// A battlefield object's `max(P, 0) + max(T, 0)`.
fn stats(o: &Object) -> i64 {
    if o.place != Place::Battlefield {
        return 0;
    }
    i64::from(o.power).max(0) + i64::from(o.toughness).max(0)
}

/// A spell card on the stack: not an ability, which has no card (CR 602.2a,
/// 603.3), and a face-down spell is one whatever its card (CR 708.2); a token
/// or a copy is not a card (CR 111.1, 707.10).
fn spell(o: &Object) -> i64 {
    let card = o.card != 0 || o.status & status::FACE_DOWN != 0;
    i64::from(o.place == Place::Stack && card && o.status & status::CARRIED == 0)
}

/// Each relative seat's mana sources on the battlefield, at most
/// [`MANA_CAP`] (`sim::leaf::mana_source`).
fn sources(v: &SeatView<'_>, program: &dyn Program, out: &mut PerSeat) {
    let objects = v
        .objects()
        .take_while(|o| matches!(o.place, Place::Battlefield | Place::Stack));
    for o in objects.filter(|o| o.place == Place::Battlefield) {
        if let Some(x) = out.get_mut(usize::from(o.controller))
            && mana_source(program, o.card, o.types, o.status)
        {
            *x = (*x + 1).min(MANA_CAP);
        }
    }
}

/// Every signal of `on` (a mask of [`Signal::bit`]) read from `v`, by relative
/// seat; a signal off `on` reads 0. `current` says the view's `chars` were
/// pulled current ([`Read::Board`], [`Read::Printed`]). One pass over the
/// board, one read of each seat's public numbers.
pub fn read(v: &SeatView<'_>, program: &dyn Program, current: bool, on: u32) -> [PerSeat; COUNT] {
    let mut out = [[0i64; SEATS]; COUNT];
    let k = v.seats().min(SEATS);
    let mut facts = [SeatFacts::default(); SEATS];
    let defs = || REGISTRY.iter().filter(|d| on & d.signal.bit() != 0);
    if defs().any(|d| matches!(d.read, Read::Seat(_))) {
        for (r, f) in facts.iter_mut().enumerate().take(k) {
            *f = v.seat_facts(r as u8);
        }
    }
    let mut board = false;
    for d in defs() {
        let row = &mut out[d.signal as usize];
        match d.read {
            Read::Seat(f) => {
                for (x, s) in row.iter_mut().zip(&facts).take(k) {
                    *x = f(s);
                }
            }
            Read::Board(_) => board = true,
            Read::View(f) => f(v, row),
            Read::Printed(f) => {
                if current {
                    f(v, program, row);
                }
            }
        }
    }
    if board && current {
        let objects = v
            .objects()
            .take_while(|o| matches!(o.place, Place::Battlefield | Place::Stack));
        for o in objects {
            let r = usize::from(o.controller);
            if r >= k {
                continue;
            }
            for d in defs() {
                if let Read::Board(f) = d.read {
                    out[d.signal as usize][r] += f(&o);
                }
            }
        }
    }
    out
}
