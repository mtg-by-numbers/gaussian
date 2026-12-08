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
//! The registered signals here are the played leaf's (`sim::leaf::Signals`),
//! read through the view instead of the store: with their default weights the
//! evaluator's value is `Leaf::Played`'s bit for bit
//! (`tests/tree/leaf_mix.rs`), and a weight row equals the played leaf's
//! `Weighted` row with the same weights. [`Signal::Mana`] (C38a) is the one
//! registered after the first six ([`PLAYED`]).
//!
//! [`Signal::Net0`] to [`Signal::Net3`] (N1) are four slots, each bound when
//! a spec resolves to a head of the seat's net that `signals` names
//! (`"net:value"`): the net reads the same view through its own pinned
//! encoder (`eval::net`), never the store. They are read by the evaluator,
//! not by [`read`], are weight 0 unless written, and no default lists them.

use gx_encode::SeatView;
use gx_encode::view::{BoardObj, Object, Place, SeatFacts};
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
    /// Net slot `k`: the head a spec binds to it, read by the evaluator's net
    /// (`eval::net`) from the same view, only when `chars` is current.
    Net(u8),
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
    /// Net slot 0: the first `"net:<head>"` a spec lists (N1).
    Net0,
    /// Net slot 1.
    Net1,
    /// Net slot 2.
    Net2,
    /// Net slot 3.
    Net3,
}

/// Signals registered with their own read: [`read`] measures them.
pub const COUNT: usize = 7;

/// Net slots, after the registered signals.
pub const NETS: usize = 4;

/// Every signal id: the registered signals, then the net slots.
pub const SLOTS: usize = COUNT + NETS;

/// The first six ids, the signals registered before `mana` (C38a). A spec
/// that reads none past them hashes as it did before any later signal was
/// registered.
pub const PLAYED: usize = 6;

/// One registered signal: its id, its name in `[seat.eval] signals`, how it
/// reads, and its weight when a seat lists it without `weights`.
pub struct Def {
    pub signal: Signal,
    pub name: &'static str,
    pub read: Read,
    pub weight: i16,
}

/// Every signal id's row, in id order. The default weights are the played
/// leaf's row (`sim::leaf::Weights::PLAYED`); a net slot's is 0.
pub static REGISTRY: [Def; SLOTS] = [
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
    net(Signal::Net0, "net0", 0),
    net(Signal::Net1, "net1", 1),
    net(Signal::Net2, "net2", 2),
    net(Signal::Net3, "net3", 3),
];

const fn net(signal: Signal, name: &'static str, k: u8) -> Def {
    Def {
        signal,
        name,
        read: Read::Net(k),
        weight: 0,
    }
}

impl Signal {
    /// Every registered signal, in id order (the net slots are
    /// [`Signal::NET`]).
    pub const ALL: [Signal; COUNT] = [
        Signal::Life,
        Signal::Hand,
        Signal::Permanents,
        Signal::Stats,
        Signal::Commander,
        Signal::Stack,
        Signal::Mana,
    ];

    /// The net slots, in id order.
    pub const NET: [Signal; NETS] = [Signal::Net0, Signal::Net1, Signal::Net2, Signal::Net3];

    /// Its registry row.
    pub fn def(self) -> &'static Def {
        &REGISTRY[self as usize]
    }

    /// Its name in `[seat.eval] signals`.
    pub fn name(self) -> &'static str {
        self.def().name
    }

    /// The registered signal named `name` (a net slot is named by its head,
    /// `"net:<head>"`, through the spec).
    pub fn of(name: &str) -> Option<Signal> {
        Signal::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Its bit in a signal mask.
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }

    /// Its net slot, if it is one.
    pub const fn slot(self) -> Option<usize> {
        match self {
            Signal::Net0 => Some(0),
            Signal::Net1 => Some(1),
            Signal::Net2 => Some(2),
            Signal::Net3 => Some(3),
            _ => None,
        }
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

/// A spell card on the stack from a lightweight [`BoardObj`].
#[inline]
fn spell_board(o: &BoardObj) -> i64 {
    let card = o.card != 0 || o.status & status::FACE_DOWN != 0;
    i64::from(o.place == Place::Stack && card && o.status & status::CARRIED == 0)
}

/// Each relative seat's mana sources on the battlefield, at most
/// [`MANA_CAP`] (`sim::leaf::mana_source`).
fn sources(v: &SeatView<'_>, program: &dyn Program, out: &mut PerSeat) {
    v.for_each_board_obj(|o| {
        if o.place == Place::Battlefield
            && let Some(x) = out.get_mut(usize::from(o.controller))
            && mana_source(program, o.card, o.types, o.status)
        {
            *x = (*x + 1).min(MANA_CAP);
        }
    });
}

/// Every signal of `on` (a mask of [`Signal::bit`]) read from `v`, by relative
/// seat; a signal off `on` reads 0. `current` says the view's `chars` were
/// pulled current ([`Read::Board`], [`Read::Printed`]). One pass over the
/// board, one read of each seat's public numbers.
pub fn read(v: &SeatView<'_>, program: &dyn Program, current: bool, on: u32) -> [PerSeat; COUNT] {
    let mut out = [[0i64; SEATS]; COUNT];
    let k = v.seats().min(SEATS);
    let mut facts = [SeatFacts::default(); SEATS];
    let defs = || {
        REGISTRY[..COUNT]
            .iter()
            .filter(|d| on & d.signal.bit() != 0)
    };
    if defs().any(|d| matches!(d.read, Read::Seat(_))) {
        for (r, f) in facts.iter_mut().enumerate().take(k) {
            *f = v.seat_facts(r as u8);
        }
    }
    let mut board = false;
    let mana_on = on & Signal::Mana.bit() != 0;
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
                if current && d.signal != Signal::Mana {
                    f(v, program, row);
                }
            }
            Read::Net(_) => {}
        }
    }
    if (board || mana_on) && current {
        let perm_on = on & Signal::Permanents.bit() != 0;
        let stats_on = on & Signal::Stats.bit() != 0;
        let stack_on = on & Signal::Stack.bit() != 0;
        v.for_each_board_obj(|o| {
            let r = usize::from(o.controller);
            if r >= k {
                return;
            }
            if o.place == Place::Battlefield {
                if perm_on {
                    out[Signal::Permanents as usize][r] += 1;
                }
                if stats_on {
                    out[Signal::Stats as usize][r] +=
                        i64::from(o.power).max(0) + i64::from(o.toughness).max(0);
                }
                if mana_on && mana_source(program, o.card, o.types, o.status) {
                    let x = &mut out[Signal::Mana as usize][r];
                    *x = (*x + 1).min(MANA_CAP);
                }
            } else if stack_on {
                out[Signal::Stack as usize][r] += spell_board(&o);
            }
        });
    }
    out
}
