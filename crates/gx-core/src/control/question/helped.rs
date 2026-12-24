//! `gx-core::control::question::helped`: which permanents and cards surely lose the payment when they
//! are given to it, tapped for convoke or exiled for delve (CR 601.2g, 702.51a, 702.66a; #6939).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".
//!
//! One tapped to help no longer adds its own mana, and one exiled pays no other cost. The judge is
//! asked about the payment after each: with it tapped or gone beside those picked already, and with
//! every way the picks can stand for pips. Only a no to all of them counts, and only where the
//! payment can surely be made with what is picked.

use super::after::{Needs, sure};
use super::*;
use gx_prog::spell::GENERIC;

/// Ways to share pips out that are looked at for one object. One with more is not told.
const WAYS: usize = 16;

/// A payment that can surely be made, with some objects already given to it.
pub(in crate::control) struct Helped {
    a: Asked,
    /// What a way to pay uses.
    needs: Needs,
    /// The objects given to it already: tapped, gone.
    did: (u32, u32),
}

impl Helped {
    /// The payment of frame `f` with the permanents in slots `picked` tapped for it, and one of the
    /// totals `rests` they leave; `None` where it is not surely payable, the question
    /// leaves something out, or it does not name one of them.
    pub fn new<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        picked: &[u16],
        rests: impl Iterator<Item = Pips>,
    ) -> Option<Self> {
        let (a, needs) = sure(cx, f)?;
        let mut me = Self::of(a, needs);
        if picked.is_empty() {
            return Some(me);
        }
        for &slot in picked {
            me.add(slot, true)?;
        }
        let mut ways = rests.take(WAYS);
        me.needs = ways.find_map(|t| {
            let way = me.a.way(&me.change(t));
            way.ok().map(|w| me.a.needs(w.plan()))
        })?;
        Some(me)
    }

    /// The payment `a` with nothing given to it yet, `needs` being what a way to pay uses.
    pub(super) const fn of(a: Asked, needs: Needs) -> Self {
        Self {
            a,
            needs,
            did: (0, 0),
        }
    }

    fn add(&mut self, slot: u16, taps: bool) -> Option<()> {
        let bit = self.a.bits(|s| s == slot);
        if bit == 0 {
            return None;
        }
        if taps {
            self.did.0 |= bit;
            // CR 601.2h: what was tapped to pay is not given up for mana after.
            self.a.kept(bit.trailing_zeros() as u8);
        } else {
            self.did.1 |= bit;
        }
        Some(())
    }

    fn change(&self, total: Pips) -> Change<'static> {
        Change {
            total: Some(total),
            tapped: self.did.0,
            gone: self.did.1,
            ..Change::default()
        }
    }

    /// Whether the way to pay stands with the object in `slot` given to it: that way does not use it,
    /// or gives it itself. Then there is nothing to ask.
    pub fn spare(&self, slot: u16) -> bool {
        let bit = self.a.bits(|s| s == slot);
        bit == 0 || self.needs.objs & bit == 0 || self.needs.helps & bit != 0
    }

    /// Whether a cost takes cards from the graveyard, so that delve could take one it needs.
    pub fn wants_cards(&self) -> bool {
        self.a.asks_for_cards()
    }

    /// How many of the cards `slots`, all alike, delve can exile before nothing pays any more.
    pub fn most(&self, slots: &[u16], total: &Pips) -> u8 {
        let mut me = Self {
            a: self.a.share(slots.len() as u32),
            ..*self
        };
        let mut t = *total;
        for (n, &s) in slots.iter().enumerate() {
            t[GENERIC] = t[GENERIC].saturating_sub(1);
            if me.add(s, false).is_none() {
                return u8::MAX;
            }
            if me.a.says(&me.change(t)) == Answer::No {
                return n as u8;
            }
        }
        u8::MAX
    }

    /// Whether the objects in slots `x` and `y` can change places in the payment.
    pub fn equals(&self, x: u16, y: u16) -> bool {
        let at = |x: u16| self.a.slots().iter().position(|&s| s == x);
        at(x).zip(at(y)).is_some_and(|(x, y)| self.a.equals(x, y))
    }

    /// Whether surely nothing pays with the object in `slot` given to it besides, whichever of the
    /// totals `rests` is left; one of `n` such questions.
    pub fn loses(
        &self,
        (slot, taps): (u16, bool),
        rests: impl Iterator<Item = Pips>,
        n: u32,
    ) -> bool {
        let mut me = Self {
            a: self.a.share(2 * n),
            ..*self
        };
        if me.add(slot, taps).is_none() {
            return false;
        }
        let mut rests = rests.enumerate();
        let mut any = false;
        let no = rests.all(|(i, t)| {
            any = true;
            i < WAYS && me.a.says(&me.change(t)) == Answer::No
        });
        any && no
    }
}
