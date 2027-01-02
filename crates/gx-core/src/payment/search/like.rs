//! `gx-core::payment::search::like`: what a position need not try, whatever it is.
//!
//! Two objects are alike when swapping them changes nothing: the same rows, taken by the same costs,
//! in the same place now. Of such objects only the first is tried. A row is free when what it uses
//! up is of no use to anything else: it is used at once, and no position goes without it.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use super::unit::{at, bits};
use crate::payment::step::bit;
use crate::payment::table::{CELLS, Goes, OBJS, Play, Row, Seat, Set, State, Zone, flag};

/// What of a table does not depend on the position.
#[derive(Clone, Copy, Debug)]
pub(super) struct Like {
    /// The first object that each is like, as the table has it.
    kin: [u8; OBJS],
    /// Where the rows of each object start, and how many.
    span: [(u8, u8); OBJS],
    /// The rows that are free.
    pub free: u64,
    /// The cards that are of use in the hand: something takes them from there, or they have rows there.
    pub hand: Set,
    /// Those that are of use in the graveyard.
    pub yard: Set,
    /// Whether life pays for anything.
    pub life: bool,
}

impl Like {
    /// `first`: the battlefield when the payment began; `odd`: objects that are like no other; `rows`:
    /// those that may be used; `help`: those that help at the end.
    pub fn new((seat, first, odd): (&Seat, Set, Set), play: &Play, rows: u64, help: u64) -> Self {
        let mut out = Self {
            kin: [0; OBJS],
            span: [(0, 0); OBJS],
            free: 0,
            hand: 0,
            yard: play.delve,
            life: false,
        };
        for (i, r) in seat.rows().iter().enumerate() {
            if let Some(s) = out.span.get_mut(usize::from(r.obj)) {
                *s = (if s.1 == 0 { i as u8 } else { s.0 }, s.1 + 1);
            }
        }
        for r in bits(rows | help).map(|i| at(&seat.row, i)) {
            let i = usize::from(r.pick).wrapping_sub(1);
            out.wants(at(&seat.from, i), at(&seat.pick, i));
            out.hand |= bit(r.obj) & seat.hand;
            out.yard |= bit(r.obj) & seat.yard;
        }
        for p in play.own {
            out.wants(p.from as u8, p.set);
        }
        if let Some(p) = play.sum {
            out.wants(p.from as u8, p.set);
        }
        out.hand |= play.near.map_or(0, |n| n.now);
        let wanted = Wanted::new(seat, play, rows, help);
        if seat.heeds {
            (out.hand, out.yard) = (Set::MAX, Set::MAX);
        } else {
            out.free = free(seat, rows, &wanted);
        }
        out.life = wanted.life;
        for x in 0..usize::from(seat.objs).min(OBJS) {
            let same = |&y: &usize| {
                usize::from(at(&out.kin, y)) == y
                    && odd & (1 << x | 1 << y) == 0
                    && out.swap((seat, first), play, rows | help, (y, x))
            };
            let first = (0..x).find(same).unwrap_or(x);
            if let Some(k) = out.kin.get_mut(x) {
                *k = first as u8;
            }
        }
        out
    }

    /// Notes that something takes `set` from zone `from`.
    fn wants(&mut self, from: u8, set: Set) {
        if from == Zone::Hand as u8 {
            self.hand |= set;
        } else if from == Zone::Yard as u8 {
            self.yard |= set;
        }
    }

    /// `s` without the cards in the hand and the graveyard that are of no use there.
    pub fn trim(&self, s: &mut State) {
        s.hand &= self.hand;
        s.yard &= self.yard;
    }

    /// Whether `set` holds a card of use where `to` puts it.
    pub fn moves(&self, seat: &Seat, to: Goes, set: Set) -> bool {
        let of = match to {
            Goes::Hand => self.hand,
            Goes::Yard => self.yard,
            _ => 0,
        };
        of & set & seat.card != 0
    }

    /// The rows of object `x`.
    fn rows<'a>(&self, seat: &'a Seat, x: usize) -> &'a [Row] {
        let (first, n) = at(&self.span, x);
        let all = usize::from(first)..usize::from(first) + usize::from(n);
        seat.rows().get(all).unwrap_or(&[])
    }

    /// Whether swapping `x` and `y` leaves the table and the play as they are, but for how much is
    /// left in the cells of each. What was not there at `first` was not begun then ([`Seat::may`]).
    fn swap(
        &self,
        (seat, first): (&Seat, Set),
        play: &Play,
        rows: u64,
        (x, y): (usize, usize),
    ) -> bool {
        let (a, b) = (1 << x, 1 << y);
        let both = |set: Set| (set & a != 0) == (set & b != 0);
        let swapped = |set: Set| if both(set) { set } else { set ^ (a | b) };
        let sets = [
            first, seat.field, seat.hand, seat.yard, seat.card, play.delve, play.keep,
        ];
        // Nobody knows whether two open steps come to the same.
        let open = (seat.tap_open | seat.go_open) & (a | b) == 0 && !seat.heeds;
        let (mine, other) = (self.rows(seat, x), self.rows(seat, y));
        if !open
            || mine.len() != other.len()
            || !sets.iter().all(|&s| both(s))
            || !play.own.iter().all(|p| both(p.set))
            || !play.near.is_none_or(|n| both(n.now) && both(n.tapped))
            || !(play.sum).is_none_or(|p| {
                both(p.set)
                    && (at(&p.of, x), at(&p.cell, x) == 0) == (at(&p.of, y), at(&p.cell, y) == 0)
                    && p.alike(x, y)
            })
        {
            return false;
        }
        let place = |r: &Row| usize::from(r.pick).wrapping_sub(1);
        // What the rows of all others pick.
        let others = bits(rows).map(|i| at(&seat.row, i));
        let mut others = others.filter(|r| usize::from(r.obj) != x && usize::from(r.obj) != y);
        if !others.all(|r| both(at(&seat.pick, place(&r)))) {
            return false;
        }
        // A cell is the same one for both, or each has its own, shared by the same of its rows.
        let one = |r: &Row| {
            let mut on = seat.rows().iter().filter(|o| o.cell == r.cell);
            r.cell != 0 && on.all(|o| o.obj == r.obj)
        };
        let pairs = || mine.iter().zip(other);
        let shared = |r: &Row, o: &Row| {
            let mut all = pairs();
            all.all(|(r2, o2)| (r.cell == r2.cell) == (o.cell == o2.cell))
        };
        pairs().all(|(r, o)| {
            let kind = seat.counters(r) == seat.counters(o);
            let cells = r.cell == o.cell || kind && one(r) && one(o) && shared(r, o);
            let picks = at(&seat.from, place(r)) == at(&seat.from, place(o))
                && swapped(at(&seat.pick, place(r))) == at(&seat.pick, place(o));
            let same = Row {
                obj: r.obj,
                cell: r.cell,
                pick: r.pick,
                ..*o
            };
            cells && picks && same == *r && (r.pick == 0) == (o.pick == 0) && !r.has(flag::OPEN)
        })
    }

    /// Whether `x` and `y` are alike in `s`.
    pub fn same(&self, seat: &Seat, s: &State, x: usize, y: usize) -> bool {
        let both = |set: Set| set >> x & 1 == set >> y & 1;
        let left = |r: &Row| match usize::from(r.cell).checked_sub(1) {
            Some(i) => at(&s.left, i),
            None => 0,
        };
        at(&self.kin, x) == at(&self.kin, y)
            && both(s.tapped)
            && both(s.field)
            && both(s.hand)
            && both(s.yard)
            && both(s.again)
            && self
                .rows(seat, x)
                .iter()
                .map(left)
                .eq(self.rows(seat, y).iter().map(left))
    }

    /// Whether an object before `x` is like it in `s`.
    pub fn later(&self, seat: &Seat, s: &State, x: u8) -> bool {
        let x = usize::from(x);
        (usize::from(at(&self.kin, x))..x).any(|y| self.same(seat, s, y, x))
    }
}

/// What the rows, the play and the helpers have a use for.
#[derive(Default)]
struct Wanted {
    /// The objects wanted untapped.
    tap: Set,
    /// Those wanted where they are.
    here: Set,
    /// Whether life pays for anything.
    life: bool,
    /// How many rows draw on each cell.
    cells: [u8; CELLS],
}

impl Wanted {
    fn new(seat: &Seat, play: &Play, rows: u64, help: u64) -> Self {
        let mut out = Self {
            here: play.delve | play.keep,
            life: play.life != 0,
            ..Self::default()
        };
        let (mut once, mut taps): (Set, Set) = (0, 0);
        for r in bits(rows).map(|i| at(&seat.row, i)) {
            let own = bit(r.obj);
            // An object with two rows, or two that tap it.
            out.here |= once & own;
            once |= own;
            if r.has(flag::TAP) {
                out.tap |= taps & own;
                taps |= own;
            }
            out.life |= r.life != 0 && !r.has(flag::HURTS);
            out.takes(
                r.picked(),
                at(&seat.pick, usize::from(r.pick).wrapping_sub(1)),
            );
            let cell = usize::from(r.cell).checked_sub(1);
            if let Some(c) = cell.and_then(|i| out.cells.get_mut(i)) {
                *c = c.saturating_add(1);
            }
        }
        for p in play.own {
            out.takes(p.goes, p.set);
        }
        if let Some(p) = play.sum {
            out.takes(p.goes, p.set);
            let cells = p.cell.iter().filter_map(|&c| usize::from(c).checked_sub(1));
            for c in cells {
                if let Some(n) = out.cells.get_mut(c) {
                    *n = n.saturating_add(1);
                }
            }
        }
        out.here |= play.near.map_or(0, |n| n.now | n.tapped);
        out.tap |= bits(help).fold(0, |s, i| s | bit(at(&seat.row, i).obj));
        out.here |= out.tap;
        out
    }

    /// Something does `goes` with objects of `set`.
    fn takes(&mut self, goes: Goes, set: Set) {
        match goes {
            Goes::Stays => self.tap |= set,
            _ => self.here |= set,
        }
    }
}

/// The rows of `rows` that take nothing which anything else can use.
fn free(seat: &Seat, rows: u64, wanted: &Wanted) -> u64 {
    let free = |&i: &usize| {
        let r = at(&seat.row, i);
        let own = bit(r.obj);
        let goes = !matches!(r.own(), Goes::Stays);
        let cell = usize::from(r.cell).checked_sub(1);
        // Used up by one use, whatever else happens.
        let once = r.has(flag::TAP) || goes && seat.field & own != 0;
        let wants = r.has(flag::TAP) && wanted.tap & own != 0 || goes && wanted.here & own != 0;
        let alone = cell.is_none_or(|i| at(&wanted.cells, i) == 1) && !r.has(flag::ENERGY);
        let plain = r.fee | r.pick == 0 && (r.takes() <= 0 || !wanted.life);
        plain && alone && once && !wants && !seat.open(&r, 0)
    };
    bits(rows).filter(free).fold(0, |s, i| s | 1 << i)
}
