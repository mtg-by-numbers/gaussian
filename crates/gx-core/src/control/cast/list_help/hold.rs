//! `gx-core::control::cast::list_help::hold`: the graveyard cards a cast from
//! the graveyard holds back from the cost legs of its caster's mana abilities
//! while the listing tests it (CR 601.2a, 601.2g-h, 118.3, 702.138a).
//!
//! A spell is on the stack before any mana ability is activated or cost paid,
//! so no mana ability may exile the card being cast. Its own cost may exile
//! other cards of that graveyard too (escape): each card is paid once, so a
//! mana ability may not also exile those. The listing walks one potential for
//! all its tests; a cast that holds cards back some leg looked at is tested
//! against a walk without them ([`Listing::hold`]).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::super::activate::{
    Afford, Met, SLOT_WORDS, bits, try_potential_into_without_life,
};
use super::super::super::{Ctx, GameStore, StepError};
use super::super::Listing;
use crate::mana;

/// The graveyard cards one cast holds back.
#[derive(Clone, Copy)]
pub(in crate::control::cast) struct YardHold {
    /// The card being cast.
    slot: u16,
    /// The graveyard cards the cast's own cost may exile ([`Listing::reserve`]).
    among: [u32; SLOT_WORDS],
    /// How many of [`among`](Self::among) that cost exiles.
    n: u16,
    /// The cards held back: [`slot`](Self::slot) and `n` of `among`, chosen
    /// once the listing's walk is known.
    skip: [u32; SLOT_WORDS],
}

impl YardHold {
    fn new(slot: u16, among: [u32; SLOT_WORDS], n: u16) -> Self {
        let mut h = Self {
            slot,
            among,
            n,
            skip: [0; SLOT_WORDS],
        };
        h.choose(None);
        h
    }

    /// Holds back the cast card and `n` of `among`: first the cards no leg of
    /// the walk `met` looked at, which change nothing, then the rest in slot
    /// order. Without the cards the cost exiles a mana ability may exile only
    /// what is left (CR 118.3, 601.2h).
    fn choose(&mut self, met: Option<&Met>) {
        let mut skip = [0u32; SLOT_WORDS];
        set(&mut skip, self.slot);
        // The wrong engine (point `escape-exiles-pay-mana`) lets a mana
        // ability exile the cards the escape cost exiles.
        let mut left = if gx_state::mutant::on("escape-exiles-pay-mana") {
            0
        } else {
            self.n
        };
        for looked in [false, true] {
            for c in bits(&self.among) {
                if left == 0 {
                    break;
                }
                if c != self.slot && !has(&skip, c) && met.is_some_and(|m| m.saw(c)) == looked {
                    set(&mut skip, c);
                    left -= 1;
                }
            }
        }
        self.skip = skip;
    }
}

fn set(s: &mut [u32; SLOT_WORDS], slot: u16) {
    if let Some(w) = s.get_mut(usize::from(slot) / 32) {
        *w |= 1 << (slot % 32);
    }
}

fn has(s: &[u32; SLOT_WORDS], slot: u16) -> bool {
    s.get(usize::from(slot) / 32)
        .is_some_and(|w| w & (1 << (slot % 32)) != 0)
}

impl<const MODS: bool, const FLEX: bool> Listing<MODS, FLEX> {
    /// Notes that the next [`Self::hold`] of `slot` holds back `n` of the
    /// graveyard cards `among` too, which the cast's own cost exiles (CR
    /// 702.138a, 601.2h). [`Self::release`] ends it.
    #[inline]
    pub(in crate::control::cast) fn reserve(
        &mut self,
        slot: u16,
        among: [u32; SLOT_WORDS],
        n: u16,
    ) {
        self.yard = Some(YardHold::new(slot, among, n));
    }

    /// The cards the cast being tested holds back, for a walk of its own
    /// (`activate::pays_for_life`); none outside a hold.
    #[inline]
    pub(in crate::control::cast) fn held(&self) -> [u32; SLOT_WORDS] {
        self.yard.map_or([0; SLOT_WORDS], |h| h.skip)
    }

    /// Holds the graveyard card in `slot` back from the cost legs of `seat`'s
    /// mana abilities while its cast is tested: it is on the stack before any
    /// mana ability is activated or cost paid (CR 601.2a, 601.2g-h, 118.3).
    /// So are the cards a [`Self::reserve`] of `slot` names.
    /// [`Self::release`] gives the listing its own potential back.
    #[inline]
    pub(in crate::control::cast) fn hold<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
    ) -> Result<(), StepError> {
        if self.yard.is_none_or(|h| h.slot != slot) {
            self.yard = Some(YardHold::new(slot, [0; SLOT_WORDS], 0));
        }
        self.hold_back(cx, seat)
    }

    /// Puts a walk of `seat`'s potential without the held cards in place of
    /// the listing's own one, when that walk is filled and some mana ability's
    /// cost leg looked at a held card ([`Met::took`]): else the supply without
    /// them is the same one, and nothing is walked.
    #[cold]
    #[inline(never)]
    pub(in crate::control::cast) fn hold_back<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<(), StepError> {
        let (Some(h), Some(m)) = (self.yard.as_mut(), self.met.as_ref()) else {
            return Ok(());
        };
        if self.shared.is_some() || self.cells.is_some() {
            return Ok(());
        }
        h.choose(Some(m));
        let skip = h.skip;
        // The wrong engine (point `yard-cast-card-pays-mana`) lets a mana
        // ability's cost exile the very card being cast.
        if !m.took(&skip) || gx_state::mutant::on("yard-cast-card-pays-mana") {
            return Ok(());
        }
        let approx = cx.env.mana_approx;
        let mut s = mana::Supply::of([0; gx_state::event::mana::CELLS]);
        let mut met = Met::new();
        try_potential_into_without_life(
            cx,
            seat,
            (skip, None, None),
            (0, 0),
            (&mut s, Some(&mut met), self.plain.as_mut()),
        )?;
        let exact = Afford::exact_of(&s, approx, cx.env.mana_approx);
        if let (Some(pot), Some(m)) = (self.full.replace(s), self.met.replace(met)) {
            self.shared = Some((pot, m, core::mem::replace(&mut self.exact, exact)));
        }
        Ok(())
    }

    /// Ends [`Self::hold`]: the listing's own potential is back in place.
    #[inline]
    pub(in crate::control::cast) fn release(&mut self) {
        self.yard = None;
        if let Some((pot, met, exact)) = self.shared.take() {
            (self.full, self.met, self.exact) = (Some(pot), Some(met), exact);
        }
    }
}
