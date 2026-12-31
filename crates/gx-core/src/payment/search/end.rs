//! `gx-core::payment::search::end`: the last payment.
//!
//! At the end the play's own parts, the late helpers and the mana are paid together (CR 601.2h).
//! What taps is one count ([`There`]): an untapped object serves a pip as a helper (CR 702.51a) or a
//! part that taps it. What leaves is another ([`Parts`]): an object can be tapped and then given up,
//! but it leaves once. The cards of the graveyard that no part takes pay generic pips (CR 702.66a).
//! A part that asks for a total is no count: it is settled first ([`End::sum`]), and the counts are made of
//! what it leaves.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::spell::GENERIC;

use super::Ask;
use super::fit::{HELPED, Parts, There, WANTS, Want, capped, serves, wants};
use super::unit::{at, bits};
use crate::payment::step::bit;
use crate::payment::table::{Feeds, Goes, OWN, Play, Row, Seat, Set, State, Sum, Zone, how};

/// The last payment of a question.
#[derive(Clone, Copy, Debug)]
pub(super) struct End<'a> {
    pub seat: &'a Seat,
    /// The battlefield when the payment began.
    pub first: Set,
    pub play: &'a Play<'a>,
    /// The rows that help with it, a bit each.
    pub help: u64,
    /// The wants: pips, and objects to tap.
    pub want: Want,
    feeds: Feeds,
}

impl<'a> End<'a> {
    /// `gone`: what was there when it began and has left since.
    pub fn new(ask: &Ask<'a>, help: u64, gone: Set) -> Self {
        let (seat, play) = (ask.seat, ask.play);
        let mut want = wants(play);
        for (w, p) in want.iter_mut().skip(8).zip(play.own) {
            if matches!(p.goes, Goes::Stays) {
                *w = p.n.into();
            }
        }
        Self {
            seat,
            first: ask.state.field | gone,
            play,
            help,
            want,
            feeds: play.feeds(seat),
        }
    }

    /// Its own parts that make objects leave, and what fits them but `took`; `yard`: only those that take from
    /// the graveyard.
    fn leaving(&self, s: &State, yard: bool, took: Set) -> Parts {
        let mut out = Parts::default();
        for (o, p) in out.part.iter_mut().zip(self.play.own) {
            if !matches!(p.goes, Goes::Stays) && (!yard || matches!(p.from, Zone::Yard)) {
                *o = (p.set & s.there(p.from) & !took, p.n);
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
        let y = self.seat.adds(r).copied().unwrap_or_default();
        let all = if y.key == how::CAPPED && capped(self.play).is_some() {
            1 << HELPED
        } else {
            serves(1 << GENERIC | u16::from(y.mask & !how::BITS))
        };
        (0..WANTS)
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

    /// [`Self::tappers`] beside `took` for the part that asks for a total: what that taps is tapped for nothing
    /// else, and what it gives up can be tapped before.
    pub fn tappers_beside(&self, s: &State, took: Set) -> impl Iterator<Item = (usize, u16)> {
        let taps = took & !self.gone(took);
        self.tappers(s).filter(move |t| taps >> t.0 & 1 == 0)
    }

    /// Those of `took`, what pays the part that asks for a total, that leave with it.
    fn gone(&self, took: Set) -> Set {
        if self.play.sum.is_none_or(|p| matches!(p.goes, Goes::Stays)) {
            0
        } else {
            took
        }
    }

    /// The parts that make objects leave, as they stand beside `took` for the part that asks for a total. A card
    /// that one part puts into the graveyard can be taken from there by the next (CR 601.2h): so many of the
    /// two are then one part, which takes the card for both, as few as pay.
    pub fn leave(&self, s: &State, took: Set) -> Parts {
        let out = self.leaving(s, false, self.gone(took));
        let (gives, takes) = match self.feeds {
            Feeds::One(gives, takes) if !out.met() => (gives, takes),
            _ => return out,
        };
        let (from, to) = (at(&out.part, gives), at(&out.part, takes));
        let fits = from.0 & self.seat.card & self.play.own.get(takes).map_or(0, |p| p.set);
        let both = |n: u8| {
            let mut out = out;
            let parts = [(gives, (from.0, from.1 - n)), (takes, (to.0, to.1 - n))];
            for (i, p) in parts.into_iter().chain([(self.play.own.len(), (fits, n))]) {
                if let Some(o) = out.part.get_mut(i) {
                    *o = p;
                }
            }
            out
        };
        let mut ways = (1..=from.1.min(to.1)).map(both);
        ways.find(Parts::met).unwrap_or(out)
    }

    /// The cards that pay for generic pips beside its own parts.
    pub fn delve(&self, s: &State, took: Set) -> u16 {
        if self.play.total[GENERIC] == 0 {
            return 0;
        }
        let fed = match self.feeds {
            Feeds::Delve(i) => self.fed(s, took, i),
            _ => 0,
        };
        let cards = self.play.delve & s.yard & !self.gone(took);
        if cards == 0 {
            return fed;
        }
        let yard = self.leaving(s, true, self.gone(took));
        let used = yard.size().saturating_sub(yard.most(!cards));
        cards.count_ones().saturating_sub(used) as u16 + fed
    }

    /// The parts that make objects leave, where the one in place `gives` puts `n` cards into the graveyard that delve
    /// can exile after that (CR 601.2h, 702.66a): those are a part of their own.
    fn giving(&self, (s, took): (&State, Set), (gives, n): (usize, u8)) -> Parts {
        let mut out = self.leaving(s, false, self.gone(took));
        let (set, all) = at(&out.part, gives);
        let cards = set & self.seat.card & self.play.delve;
        let split = [
            (gives, (set, all.saturating_sub(n))),
            (self.play.own.len(), (cards, n)),
        ];
        for (i, p) in split {
            if let Some(o) = out.part.get_mut(i) {
                *o = p;
            }
        }
        out
    }

    /// At most so many cards go to the graveyard with a part, for delve.
    pub fn gives(&self) -> u32 {
        match self.feeds {
            Feeds::Delve(i) => self.play.own.get(i).map_or(0, |p| p.n.into()),
            _ => 0,
        }
    }

    /// The most cards that the part in place `gives` can leave in the graveyard for delve.
    fn fed(&self, s: &State, took: Set, gives: usize) -> u16 {
        let most = self.play.own.get(gives).map_or(0, |p| p.n);
        let met = |&n: &u8| self.giving((s, took), (gives, n)).met();
        (1..=most).rev().find(met).unwrap_or(0).into()
    }

    /// What its own parts take where the rest is paid with `cards` that delve exiles: as few cards of the graveyard as
    /// can be, and so many that go there with a part as are still needed.
    pub fn picks(&self, s: &State, took: Set, cards: u16) -> [Set; OWN] {
        let last = self.play.delve;
        let Feeds::Delve(i) = self.feeds else {
            return self.leave(s, took).pick(last);
        };
        let there = (last & s.yard & !self.gone(took)).count_ones() as u16;
        let n = cards.saturating_sub(there).min(u8::MAX.into()) as u8;
        let mut out = self.giving((s, took), (i, n)).pick(last);
        let more = out.get_mut(self.play.own.len()).map_or(0, core::mem::take);
        if let Some(o) = out.get_mut(i) {
            *o |= more;
        }
        out
    }

    /// Whether everything is paid in `s` with the mana `there`.
    pub fn paid(&self, s: &State, there: There) -> bool {
        self.owed(s, s.life, s.tapped) && self.sum(s, there).is_some()
    }

    /// Whether the mana `there` and what is not in `took` pay all that is counted.
    fn counted(&self, s: &State, mut there: There, took: Set) -> bool {
        if !self.leave(s, took).met() {
            return false;
        }
        there.add(serves(1 << GENERIC), self.delve(s, took));
        for (_, w) in self.tappers_beside(s, took) {
            there.add(w, 1);
        }
        debug_assert!(!there.full);
        there.covers(&self.want, u16::MAX, |_| 0)
    }

    /// The objects that pay its part that asks for a total where the rest is paid with the mana `there`;
    /// `None` where not all of it can be paid.
    pub fn sum(&self, s: &State, there: There) -> Option<Set> {
        match self.play.sum {
            None => self.counted(s, there, 0).then_some(0),
            // Its counters are theirs whatever else they do ([`Self::owed`] asks for them).
            Some(p) if p.spares() => self.counted(s, there, 0).then_some(0),
            Some(p) => self.most(s, &there, p, (p.there(s), 0)),
        }
    }

    /// What else object `x`, which could pay the part `p`, could do at the end, a bit each.
    fn others(&self, s: &State, p: &Sum, x: usize) -> u16 {
        if p.taps {
            return self.tappers(s).find(|t| t.0 == x).map_or(0, |t| t.1);
        }
        let parts = self.leaving(s, false, 0).part.into_iter().map(|p| p.0);
        let fits = parts.chain([self.play.delve & s.yard]).enumerate();
        fits.fold(0, |m, (i, set)| m | ((set >> x & 1) as u16) << i)
    }

    /// [`Self::sum`] with `took` taken for it already, and more of `fits` alone, each of which goes together with
    /// those. What adds the most goes next. Where it is left for something else, so is each that could do the same
    /// and goes together with the same: the two could change places. It is not left for nothing, unless it keeps
    /// others out.
    fn most(&self, s: &State, there: &There, p: &Sum, (fits, took): (Set, Set)) -> Option<Set> {
        if p.pays(took) {
            return self.counted(s, *there, took).then_some(took);
        }
        if !p.pays(fits | took) {
            return None;
        }
        let x = bits(fits.into()).max_by_key(|&x| at(&p.of, x))?;
        let mine = self.others(s, p, x);
        let beside = fits & !(1 << x) & at(&p.with, x);
        let with = self.most(s, there, p, (beside, took | 1 << x));
        if with.is_some() || mine == 0 && beside | 1 << x == fits {
            return with;
        }
        let same = |y: usize| p.alike(x, y) && self.others(s, p, y) == mine;
        let rest = bits(fits.into()).filter(|&y| y != x && !same(y));
        let rest = rest.fold(0, |m, y| m | 1 << y);
        self.most(s, there, p, (rest, took))
    }

    /// Whether the life, of `there`, and the energy of its own cost are there (CR 119.4), what it keeps, and
    /// what it needs near with `tapped` tapped, or for its part that asks for a total.
    pub fn owed(&self, s: &State, there: i32, tapped: Set) -> bool {
        let life = i32::from(self.play.life);
        let kept = self.play.keep & !s.field == 0;
        (life == 0 || there >= life)
            && s.energy >= self.play.energy
            && kept
            && self.play.near.is_none_or(|n| n.met(s, tapped))
            && self.play.sum.is_none_or(|p| p.pays(p.there(s)))
    }
}

const _: () = assert!(WANTS <= u16::BITS as usize);
