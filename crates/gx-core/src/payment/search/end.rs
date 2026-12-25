//! `gx-core::payment::search::end`: the last payment, and whether it can still come about.
//!
//! At the end the play's own parts, the late helpers and the mana are paid together (CR 601.2h).
//! What taps is one count ([`There`]): an untapped object serves a pip as a helper (CR 702.51a) or a
//! part that taps it. What leaves is another ([`Parts`]): an object can be tapped and then given up,
//! but it leaves once. The cards of the graveyard that no part takes pay generic pips (CR 702.66a).
//!
//! [`End::hope`] is a proven bound: it leaves conflicts out, so a no is a no whatever is done.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::spell::GENERIC;

use super::fit::{Parts, There, WANTS, Want, wants};
use super::unit::{Bill, TOTAL, at, bits, mask_of};
use crate::payment::step::bit;
use crate::payment::table::{
    Goes, OWN, Play, Row, Seat, Set, State, YIELDS, Yield, Zone, flag, how,
};

/// More uses than any payment has.
const MANY: u32 = 1 << 12;

/// What one use of a yield can give at most: the pips of the total that some unit of it pays, how
/// many units, and how many more than its fee takes.
#[derive(Clone, Copy, Debug, Default)]
struct Top {
    wants: u16,
    units: u32,
    net: u32,
}

impl Top {
    /// The better of both in everything.
    fn or(self, o: Self) -> Self {
        Self {
            wants: self.wants | o.wants,
            units: self.units.max(o.units),
            net: self.net.max(o.net),
        }
    }
}

/// The last payment of a question.
#[derive(Clone, Copy, Debug)]
pub(super) struct End<'a> {
    pub seat: &'a Seat,
    pub play: &'a Play<'a>,
    /// The rows that may be used before it, a bit each.
    pub rows: u64,
    /// The rows that help with it.
    pub help: u64,
    /// The wants: pips, and objects to tap.
    pub want: Want,
    /// The wants and units of each yield.
    adds: [(u16, u8); YIELDS],
    /// The cards that some row can put into the hand.
    to_hand: Set,
    /// Those that some row can put into the graveyard.
    to_yard: Set,
}

impl<'a> End<'a> {
    pub fn new(seat: &'a Seat, play: &'a Play<'a>, rows: u64, help: u64) -> Self {
        let mut want = wants(&play.total);
        for (w, p) in want.iter_mut().skip(8).zip(play.own) {
            if matches!(p.goes, Goes::Stays) {
                *w = p.n.into();
            }
        }
        let bill = Bill {
            pips: play.total,
            either: 0,
            admit: play.admit,
        };
        let mut adds = [(0, 0); YIELDS];
        for (o, y) in adds.iter_mut().zip(&seat.add).take(seat.yields.into()) {
            *o = top(&bill, y);
        }
        let (mut to_hand, mut to_yard) = (0, 0);
        for r in bits(rows).map(|i| at(&seat.row, i)) {
            let picks = at(&seat.pick, usize::from(r.pick).wrapping_sub(1));
            for (goes, set) in [(r.own(), bit(r.obj)), (r.picked(), picks)] {
                match goes {
                    Goes::Hand => to_hand |= set & seat.card,
                    Goes::Yard => to_yard |= set & seat.card,
                    _ => {}
                }
            }
        }
        Self {
            seat,
            play,
            rows,
            help,
            want,
            adds,
            to_hand,
            to_yard,
        }
    }

    /// The most that can be in each zone from `s` on. What is on the battlefield does not come
    /// back; a hand and a graveyard can gain.
    fn ahead(&self, s: &State) -> State {
        State {
            hand: s.hand | self.to_hand,
            yard: s.yard | self.to_yard,
            ..*s
        }
    }

    /// Its own parts that make objects leave; `yard`: only those that take from the graveyard.
    fn leaving(&self, s: &State, yard: bool) -> Parts {
        let mut out = Parts::default();
        for (o, p) in out.part.iter_mut().zip(self.play.own) {
            if !matches!(p.goes, Goes::Stays) && (!yard || matches!(p.from, Zone::Yard)) {
                *o = (p.set & s.there(p.from), p.n);
            }
        }
        out
    }

    /// The parts of its own that `x` can be tapped for, as wants.
    fn taps(&self, x: Set, s: &State) -> u16 {
        let mut out = 0;
        for (i, p) in self.play.own.iter().enumerate().take(OWN) {
            if matches!(p.goes, Goes::Stays) && p.set & s.there(p.from) & !s.tapped & x != 0 {
                out |= 1 << (8 + i);
            }
        }
        out
    }

    /// What row `r` helps with: the wants its unit serves.
    pub fn helps(&self, r: &Row) -> u16 {
        let types = self.seat.adds(r).map_or(0, |y| y.mask & !how::BITS);
        let all = 1 << GENERIC | u16::from(types);
        (0..=GENERIC)
            .filter(|&g| all >> g & 1 != 0 && at(&self.want, g) != 0)
            .fold(0, |w, g| w | 1 << g)
    }

    /// The untapped objects that serve a want when tapped now, with those wants.
    pub fn tappers(&self, s: &State) -> impl Iterator<Item = (usize, u16)> {
        let mut objs = 0;
        for i in bits(self.help) {
            let r = at(&self.seat.row, i);
            if self.seat.can(&r, s) {
                objs |= bit(r.obj);
            }
        }
        for p in self.play.own {
            if matches!(p.goes, Goes::Stays) {
                objs |= p.set & s.there(p.from) & !s.tapped;
            }
        }
        bits(objs.into()).map(move |x| {
            let of = bits(self.help).map(|i| at(&self.seat.row, i));
            let mine = of.filter(|r| usize::from(r.obj) == x && self.seat.can(r, s));
            let helps = mine.fold(0, |w, r| w | self.helps(&r));
            (x, helps | self.taps(1 << x, s))
        })
    }

    /// The parts that make objects leave, as they stand.
    pub fn leave(&self, s: &State) -> Parts {
        self.leaving(s, false)
    }

    /// The cards that pay for generic pips beside its own parts.
    pub fn delve(&self, s: &State) -> u16 {
        let cards = self.play.delve & s.yard;
        if cards == 0 || at(&self.want, GENERIC) == 0 {
            return 0;
        }
        let yard = self.leaving(s, true);
        let used = yard.size().saturating_sub(yard.most(!cards));
        cards.count_ones().saturating_sub(used) as u16
    }

    /// Whether everything is paid in `s` with the mana `there`.
    pub fn paid(&self, s: &State, mut there: There) -> bool {
        if !self.owed(s) || !self.leave(s).met() {
            return false;
        }
        there.add(1 << GENERIC, self.delve(s));
        for (_, w) in self.tappers(s) {
            there.add(w, 1);
        }
        debug_assert!(!there.full);
        there.covers(&self.want)
    }

    /// Whether the life and the energy of its own cost are there (CR 119.4).
    fn owed(&self, s: &State) -> bool {
        let life = i32::from(self.play.life);
        (life == 0 || s.life >= life) && s.energy >= self.play.energy
    }

    /// How often row `r` can be used from `s` on, at most.
    pub fn uses(&self, r: &Row, s: &State) -> u32 {
        let (own, seat) = (bit(r.obj), self.seat);
        let mut n = MANY;
        let mut most = |k: u32| n = n.min(k);
        if seat.field & own != 0 && s.field & own == 0 {
            return 0;
        }
        // A card that leaves a hand or a graveyard can come back there.
        let back = seat.hand & self.to_hand | seat.yard & self.to_yard;
        if r.has(flag::TAP) {
            most(u32::from(s.tapped & own == 0));
        }
        if !matches!(r.own(), Goes::Stays) && back & own == 0 {
            most(1);
        }
        if r.life != 0 && !r.has(flag::HURTS) {
            most(s.life.max(0) as u32 / u32::from(r.life));
        }
        if r.uses != 0 {
            let left = match usize::from(r.cell).checked_sub(1) {
                _ if r.has(flag::ENERGY) => s.energy.into(),
                Some(i) if at(&s.left, i) != u8::MAX => at(&s.left, i).into(),
                _ => MANY,
            };
            most(left / u32::from(r.uses));
        }
        most(self.picks(r, s));
        n
    }

    /// How often what `r` picks is there from `s` on, at most.
    fn picks(&self, r: &Row, s: &State) -> u32 {
        let Some(i) = usize::from(r.pick).checked_sub(1).filter(|_| r.n != 0) else {
            return MANY;
        };
        let (set, ahead) = (at(&self.seat.pick, i), self.ahead(s));
        let from = match at(&self.seat.from, i) {
            1 => ahead.hand,
            2 => ahead.yard,
            _ if matches!(r.picked(), Goes::Stays) => s.field & !s.tapped,
            _ => s.field,
        };
        let times = (set & from).count_ones() / u32::from(r.n);
        // What is on the battlefield does not come back; a card can come to the others again.
        if times == 0 || at(&self.seat.from, i) == Zone::Field as u8 {
            times
        } else {
            MANY
        }
    }

    /// Whether something may still come of `s` with the mana `there`, `units` in all.
    pub fn hope(&self, s: &State, mut there: There, mut units: u32) -> bool {
        // Life, energy, the battlefield and what is untapped only grow less.
        let ahead = self.ahead(s);
        if !self.owed(s) || !self.leave(&ahead).met() {
            return false;
        }
        let cards = (self.play.delve & ahead.yard).count_ones();
        there.add(1 << GENERIC, cards as u16);
        units += cards;
        for (_, w) in self.tappers(s) {
            there.add(w, 1);
            units += 1;
        }
        // An object's rows with {T}: one of them, once.
        let (mut of, mut best) = (u8::MAX, Top::default());
        for i in bits(self.rows) {
            let r = at(&self.seat.row, i);
            let (uses, top) = (self.uses(&r, s), self.top(&r));
            if uses == 0 || top.units == 0 {
                continue;
            }
            if r.has(flag::TAP) && uses == 1 {
                if of != r.obj {
                    there.add(best.wants, best.units as u16);
                    units += best.net;
                    (of, best) = (r.obj, Top::default());
                }
                best = best.or(top);
            } else {
                there.add(top.wants, (top.units * uses).min(u16::MAX.into()) as u16);
                units += top.net * uses;
            }
        }
        there.add(best.wants, best.units as u16);
        units += best.net;
        let need: u32 = self.want.iter().map(|&w| u32::from(w)).sum();
        there.full || units >= need && there.covers(&self.want)
    }

    /// The most that one use of `r` gives.
    fn top(&self, r: &Row) -> Top {
        let Some(i) = usize::from(r.add).checked_sub(1) else {
            return Top::default();
        };
        let (wants, units) = at(&self.adds, i);
        let fee = self.seat.costs(r).map_or(0, |f| {
            let pips: u32 = f.pips.iter().map(|&p| u32::from(p)).sum();
            pips + u32::from(f.either != 0)
        });
        Top {
            wants,
            units: units.into(),
            net: u32::from(units).saturating_sub(fee),
        }
    }
}

/// The pips of `bill` that a unit of `y` can pay, and how many units it has.
fn top(bill: &Bill, y: &Yield) -> (u16, u8) {
    let (mut wants, mut n) = (0, 0u8);
    for &w in &y.words {
        let key = gx_state::event::mana::key_of(w);
        wants |= bill.reach(key, mask_of(w));
        n = n.saturating_add(gx_state::event::mana::count(w).min(255) as u8);
    }
    if y.mask & how::BITS != how::HELP {
        wants |= bill.reach(y.key, y.mask & !how::BITS);
        n = n.saturating_add(y.n);
    }
    ((wants & TOTAL) as u16, n)
}

const _: () = assert!(WANTS <= u16::BITS as usize);
