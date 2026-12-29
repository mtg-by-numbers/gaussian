//! `gx-core::payment::search::end`: the last payment.
//!
//! At the end the play's own parts, the late helpers and the mana are paid together (CR 601.2h).
//! What taps is one count ([`There`]): an untapped object serves a pip as a helper (CR 702.51a) or a
//! part that taps it. What leaves is another ([`Parts`]): an object can be tapped and then given up,
//! but it leaves once. The cards of the graveyard that no part takes pay generic pips (CR 702.66a).
//! A part that asks for a total power is no count: it is settled first ([`End::strong`]), and the
//! counts are made of what it leaves.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::spell::GENERIC;

use super::Ask;
use super::fit::{HELPED, Parts, There, WANTS, Want, capped, serves, wants};
use super::unit::{at, bits};
use crate::payment::step::bit;
use crate::payment::table::{Goes, OWN, Play, Power, Row, Seat, Set, State, Zone, how};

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

    /// The parts that make objects leave, as they stand.
    pub fn leave(&self, s: &State) -> Parts {
        self.leaving(s, false)
    }

    /// The cards that pay for generic pips beside its own parts.
    pub fn delve(&self, s: &State) -> u16 {
        let cards = self.play.delve & s.yard;
        if cards == 0 || self.play.total[GENERIC] == 0 {
            return 0;
        }
        let yard = self.leaving(s, true);
        let used = yard.size().saturating_sub(yard.most(!cards));
        cards.count_ones().saturating_sub(used) as u16
    }

    /// Whether everything is paid in `s` with the mana `there`.
    pub fn paid(&self, s: &State, there: There) -> bool {
        self.owed(s, s.life) && self.leave(s).met() && self.strong(s, there).is_some()
    }

    /// Whether the mana `there` and what taps and is not in `took` pay all that is counted.
    fn counted(&self, s: &State, mut there: There, took: Set) -> bool {
        there.add(serves(1 << GENERIC), self.delve(s));
        for (_, w) in self.tappers(s).filter(|t| took >> t.0 & 1 == 0) {
            there.add(w, 1);
        }
        debug_assert!(!there.full);
        there.covers(&self.want, u16::MAX, |_| 0)
    }

    /// The objects that are tapped for its part by power where the rest is paid with the mana `there`;
    /// `None` where not all of it can be paid.
    pub fn strong(&self, s: &State, there: There) -> Option<Set> {
        match self.play.power {
            None => self.counted(s, there, 0).then_some(0),
            Some(p) => self.stronger(s, &there, p, (p.set & s.field & !s.tapped, 0)),
        }
    }

    /// [`Self::strong`] with `took` tapped for it already, and more of `fits` alone. The strongest goes next.
    /// Where it is left for something else, so is each that serves the same: the two could change places.
    fn stronger(
        &self,
        s: &State,
        there: &There,
        p: &Power,
        (fits, took): (Set, Set),
    ) -> Option<Set> {
        if p.pays(took) {
            return self.counted(s, *there, took).then_some(took);
        }
        if !p.pays(fits | took) {
            return None;
        }
        let x = bits(fits.into()).max_by_key(|&x| at(&p.of, x))?;
        let serves = |x: usize| self.tappers(s).find(|t| t.0 == x).map_or(0, |t| t.1);
        let mine = serves(x);
        let with = self.stronger(s, there, p, (fits & !(1 << x), took | 1 << x));
        if with.is_some() || mine == 0 {
            return with;
        }
        let others = bits(fits.into()).filter(|&y| serves(y) != mine);
        let others = others.fold(0, |m, y| m | 1 << y);
        self.stronger(s, there, p, (others, took))
    }

    /// Whether the life, of `there`, and the energy of its own cost are there (CR 119.4), what it keeps, and
    /// what it needs near, or untapped for its power.
    pub fn owed(&self, s: &State, there: i32) -> bool {
        let life = i32::from(self.play.life);
        let kept = self.play.keep & !s.field == 0;
        let near = |(set, n): (Set, u8)| (set & (s.field | s.hand)).count_ones() >= n.into();
        (life == 0 || there >= life)
            && s.energy >= self.play.energy
            && kept
            && self.play.near.is_none_or(near)
            && (self.play.power).is_none_or(|p| p.pays(p.set & s.field & !s.tapped))
    }
}

const _: () = assert!(WANTS <= u16::BITS as usize);
