//! `gx-core::payment::search::fit`: whether what is there covers what is wanted, by counting.
//!
//! Something wanted is a kind of pip or a part of a cost, with how many. Something there is a set of
//! the wants it can serve, with how many. All are served exactly when no group of wants asks for more
//! than what serves any of the group has (Hall's theorem, with counts).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use super::unit::{at, bits};
use crate::payment::table::{OBJS, OWN, Play, Set};
use gx_prog::spell::{GENERIC, Pips};

/// Wants of the last payment: the eight groups of the total, then what the play's own parts tap, then
/// [`HELPED`].
pub(super) const WANTS: usize = HELPED + 1;
/// The generic pips that capped help may pay ([`Play::most`]), where that is not all of them: the others are
/// wanted as generic ones then. What pays a generic pip pays one of these too ([`serves`]).
pub(super) const HELPED: usize = 8 + OWN;
/// Different things there: the kinds of mana, the cards that pay generic pips, and every object that taps.
const ITEMS: usize = super::unit::KINDS + 1 + OBJS;

/// How many of each want.
pub(super) type Want = [u16; WANTS];

/// What is there: the wants it serves, a bit each, and how many.
#[derive(Clone, Copy, Debug)]
pub(super) struct There {
    item: [(u16, u16); ITEMS],
    n: usize,
    /// Something did not fit in.
    pub full: bool,
}

impl There {
    pub const EMPTY: Self = Self {
        item: [(0, 0); ITEMS],
        n: 0,
        full: false,
    };

    /// The items.
    pub fn items(&self) -> &[(u16, u16)] {
        self.item.get(..self.n).unwrap_or(&[])
    }

    /// Adds `n` that serve `wants`.
    pub fn add(&mut self, wants: u16, n: u16) {
        if wants == 0 || n == 0 {
            return;
        }
        let used = self.item.get_mut(..self.n).unwrap_or(&mut []);
        if let Some(i) = used.iter_mut().find(|i| i.0 == wants) {
            i.1 = i.1.saturating_add(n);
        } else {
            self.push(wants, n);
        }
    }

    /// Adds an item of its own.
    pub fn push(&mut self, wants: u16, n: u16) {
        match self.item.get_mut(self.n) {
            Some(i) => {
                *i = (wants, n);
                self.n += 1;
            }
            None => self.full = true,
        }
    }

    /// Takes `n` of item `i`.
    fn take(&mut self, i: usize, n: u16) {
        if let Some(i) = self.item.get_mut(i) {
            i.1 = i.1.saturating_sub(n);
        }
    }

    /// Whether it covers `want`; `more` is what else serves a group of wants, and `wide` the wants that
    /// all of that serves.
    pub fn covers(&self, want: &Want, wide: u16, more: impl Fn(u16) -> u32) -> bool {
        let asked = want.iter().enumerate().filter(|w| *w.1 != 0);
        let all = asked.fold(0u16, |a, (i, _)| a | 1 << i);
        let holds = |group: u16| {
            let need: u32 = bits(group.into()).map(|i| u32::from(at(want, i))).sum();
            let serve = |i: &(u16, u16)| u32::from(i.0 & group != 0) * u32::from(i.1);
            let serve: u32 = self.items().iter().map(serve).sum();
            serve >= need || serve + more(group) >= need
        };
        if !holds(all) {
            return false;
        }
        // What everything serves is asked for with all the rest; so all other groups are without it.
        let rest = all & !self.items().iter().fold(wide, |a, i| a & i.0);
        let mut group = rest;
        while group != 0 {
            if group != all && !holds(group) {
                return false;
            }
            group = (group - 1) & rest;
        }
        true
    }

    /// Who serves what, where [`Self::covers`] says that all are served: calls `gives` with an item's
    /// place, a want and how many.
    pub fn share(mut self, mut want: Want, mut gives: impl FnMut(usize, usize, u16)) {
        for g in 0..WANTS {
            for i in 0..self.n {
                let (wants, n) = at(&self.item, i);
                if wants & 1 << g == 0 {
                    continue;
                }
                // The most of it that leaves the rest served.
                let (mut lo, mut hi) = (0, n.min(at(&want, g)));
                let mut mid = hi;
                while lo < hi {
                    let (mut rest, mut left) = (self, want);
                    rest.take(i, mid);
                    if let Some(w) = left.get_mut(g) {
                        *w -= mid;
                    }
                    if rest.covers(&left, u16::MAX, |_| 0) {
                        lo = mid;
                    } else {
                        hi = mid - 1;
                    }
                    mid = hi - (hi - lo) / 2;
                }
                if lo != 0 {
                    self.take(i, lo);
                    if let Some(w) = want.get_mut(g) {
                        *w -= lo;
                    }
                    gives(i, g, lo);
                }
            }
        }
    }
}

/// The wants served by what can pay the pips `pips`.
pub(super) const fn serves(pips: u16) -> u16 {
    pips | (pips >> GENERIC & 1) << HELPED
}

/// The total of `play` as wants.
pub(super) fn wants(play: &Play) -> Want {
    let mut out = [0; WANTS];
    for (o, &p) in out.iter_mut().zip(&play.total) {
        *o = p.into();
    }
    if let Some(n) = capped(play) {
        out[GENERIC] -= n;
        out[HELPED] = n;
    }
    out
}

/// How many generic pips capped help may pay, where that is not all of them.
pub(super) fn capped(play: &Play) -> Option<u16> {
    let total: &Pips = &play.total;
    (play.most < total[GENERIC]).then_some(play.most.into())
}

/// Parts of a cost that take different objects: what fits each now, and how many it takes.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Parts {
    pub part: [(Set, u8); OWN],
}

impl Parts {
    /// The most objects of `of` that they can take together.
    pub fn most(&self, of: Set) -> u32 {
        let group = |g: usize| {
            let (mut set, mut out) = (0, 0);
            for (i, &(fits, n)) in self.part.iter().enumerate() {
                if g >> i & 1 != 0 {
                    set |= fits;
                } else {
                    out += u32::from(n);
                }
            }
            out + (set & of).count_ones()
        };
        (0..1 << OWN).map(group).min().unwrap_or(0)
    }

    /// How many objects they take.
    pub fn size(&self) -> u32 {
        self.part.iter().map(|p| u32::from(p.1)).sum()
    }

    /// Whether every part finds its objects.
    pub fn met(&self) -> bool {
        self.size() == 0 || self.most(Set::MAX) >= self.size()
    }

    /// How many objects of `last` they have to take at least.
    fn need(&self, last: Set) -> u32 {
        self.size().saturating_sub(self.most(!last))
    }

    /// Picks for every part, where [`Self::met`]: as few of `last` as can be.
    pub fn pick(mut self, last: Set) -> [Set; OWN] {
        let (mut out, mut need) = ([0; OWN], self.need(last));
        for x in bits((!last).into()).chain(bits(last.into())) {
            let x: Set = 1 << x;
            for i in 0..OWN {
                let (fits, n) = at(&self.part, i);
                if n == 0 || fits & x == 0 {
                    continue;
                }
                let mut rest = self;
                for (j, p) in rest.part.iter_mut().enumerate() {
                    *p = (p.0 & !x, p.1 - u8::from(i == j));
                }
                // An object of `last` is one of those that have to be, any other changes nothing.
                let left = need - u32::from(x & last != 0 && need != 0);
                if rest.met() && rest.need(last) <= left {
                    (self, need) = (rest, left);
                    if let Some(o) = out.get_mut(i) {
                        *o |= x;
                    }
                    break;
                }
            }
        }
        out
    }
}
