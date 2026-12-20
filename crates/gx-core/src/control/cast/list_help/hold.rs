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
//! Cost: a graveyard cast without an escape exile holds back its one card,
//! tested with one bit of the walk's [`Met`]; the slot sets of an escape
//! exile ([`Listing::reserve`]) are read only on that cast's own cold path.
//!
//! The card is on the stack before any mana ability is activated, so an
//! activation condition is read without it in the graveyard (CR 601.2a,
//! 601.2g, 602.5b): a creature whose power counts the graveyard's creature
//! cards is smaller. A listing whose walk read some condition ([`Met::cond`])
//! is walked again with the card put on the stack under an undo mark
//! (`on_stack::put`), the way the cast frame moves it, and taken back
//! ([`Listing::walk_moved`]). A walk that read none tests one more bool, and
//! only where it would otherwise return.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::super::activate::{
    Afford, Met, PlainMemo, SLOT_WORDS, SkipSlots, bits, pays_for_life, potential_cells_only,
    try_potential_into_without_life,
};
use super::super::super::{Ctx, GameStore, StepError};
use super::super::{Listing, on_stack};
use crate::mana;
use gx_prog::spell::Pips;

/// The cast listing's cells-only walk of `seat`'s mana (`activate::potential_cells_only`),
/// refused when it read an activation condition in a program with casting
/// records (`Env::cond_read`, `Env::has_casting`): a cast from the graveyard
/// is then walked with its card on the stack, which only the full walk's
/// [`Listing::hold_back`] does (CR 601.2a, 602.5b). A program without casting
/// records walks as before.
#[inline]
pub(in crate::control::cast) fn cells_only<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cells: &mut [u32; gx_state::event::mana::CELLS],
    memo: Option<&mut PlainMemo>,
) -> Result<bool, StepError> {
    if !cx.env.has_casting {
        return potential_cells_only(cx, seat, cells, memo);
    }
    let outer = core::mem::take(&mut cx.env.cond_read);
    let ok = potential_cells_only(cx, seat, cells, memo);
    let read = core::mem::replace(&mut cx.env.cond_read, outer);
    cx.env.cond_read |= read;
    Ok(ok? && !(read && !reads_in_yard()))
}

/// False. The wrong engine (point `listing-reads-condition-in-yard`) reads
/// every condition with the card cast still in the graveyard.
#[inline(always)]
fn reads_in_yard() -> bool {
    gx_state::mutant::on("listing-reads-condition-in-yard")
}

/// The graveyard cards one cast holds back: the card cast, and the exile of
/// its own escape cost when [`Listing::reserve`] named one.
#[derive(Clone, Copy)]
pub(in crate::control::cast) struct YardHold {
    /// The card being cast.
    slot: u16,
    /// How many cards the escape cost exiles, and the graveyard cards it may
    /// exile; `None` for every other graveyard cast.
    esc: Option<(u16, [u32; SLOT_WORDS])>,
}

/// The cast card `slot` and `n` of the cards `among`: first the cards no leg
/// of the walk `met` looked at, which change nothing, then the rest in slot
/// order. Without the cards the cost exiles a mana ability may exile only
/// what is left (CR 118.3, 601.2h).
#[cold]
fn choose(
    slot: u16,
    (n, among): (u16, &[u32; SLOT_WORDS]),
    met: Option<&Met>,
) -> [u32; SLOT_WORDS] {
    let mut skip = [0u32; SLOT_WORDS];
    set(&mut skip, slot);
    // The wrong engine (point `escape-exiles-pay-mana`) lets a mana ability
    // exile the cards the escape cost exiles.
    let mut left = if gx_state::mutant::on("escape-exiles-pay-mana") {
        0
    } else {
        n
    };
    for looked in [false, true] {
        for c in bits(among) {
            if left == 0 {
                break;
            }
            if c != slot && !has(&skip, c) && met.is_some_and(|m| m.saw(c)) == looked {
                set(&mut skip, c);
                left -= 1;
            }
        }
    }
    skip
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
        self.yard = Some(YardHold {
            slot,
            esc: Some((n, among)),
        });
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
        if self.yard.as_ref().is_none_or(|h| h.slot != slot) {
            self.yard = Some(YardHold { slot, esc: None });
        }
        self.hold_back(cx, seat)
    }

    /// Puts a walk of `seat`'s potential without the held cards in place of
    /// the listing's own one, when that walk is filled and some mana ability's
    /// cost leg looked at a held card ([`Met::took_slot`], [`Met::took`]), or
    /// some ready test read an activation condition ([`Met::cond`]: then with
    /// the card cast on the stack, [`Self::walk_moved`]). Else the supply
    /// without them is the same one, and nothing is walked.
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
        let (Some(h), Some(m)) = (self.yard.as_ref(), self.met.as_ref()) else {
            return Ok(());
        };
        if self.shared.is_some() || self.cells.is_some() {
            return Ok(());
        }
        let slot = h.slot;
        let esc = h
            .esc
            .as_ref()
            .map(|(n, among)| choose(slot, (*n, among), Some(m)));
        let took = match &esc {
            None => m.took_slot(slot),
            Some(skip) => m.took(skip),
        };
        // The wrong engine (point `yard-cast-card-pays-mana`) lets a mana
        // ability's cost exile the very card being cast.
        if !took || gx_state::mutant::on("yard-cast-card-pays-mana") {
            if !m.cond || reads_in_yard() {
                return Ok(());
            }
            return self.walk_moved(cx, seat, esc);
        }
        if m.cond && !reads_in_yard() {
            return self.walk_moved(cx, seat, esc);
        }
        match esc {
            None => self.walk_without(cx, seat, [Some(slot), None]),
            Some(skip) => self.walk_without(cx, seat, skip),
        }
    }

    /// Walks `seat`'s potential without `skip` and puts it in place of the
    /// listing's own one, which [`Self::release`] restores.
    #[cold]
    #[inline(never)]
    fn walk_without<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
        S: SkipSlots,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        skip: S,
    ) -> Result<(), StepError> {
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

    /// [`Self::walk_without`] the held cards with the card cast put on the
    /// stack first, under an undo mark rolled back after the walk, as the cast
    /// frame moves it before any mana ability is activated (CR 601.2a, 601.2g,
    /// 602.5b). The spell is the card's own face where it lies, and its
    /// routine; `esc` is the escape exile's cards [`Self::hold_back`] chose.
    #[cold]
    #[inline(never)]
    fn walk_moved<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        esc: Option<[u32; SLOT_WORDS]>,
    ) -> Result<(), StepError> {
        let Some(slot) = self.yard.as_ref().map(|h| h.slot) else {
            return Ok(());
        };
        let at =
            cx.g.regions()
                .slots
                .get(usize::from(slot))
                .map(|s| (s.card, s.face));
        let (card, face) = at.unwrap_or((0, 0));
        let prog = cx.env.derive.prog;
        let routine = prog.spell(card, face).map_or(0, |s| s.routine);
        let mark = on_stack::put(cx, (slot, seat), (routine, face));
        let walked = match mark {
            Some((_, Err(e))) => Err(e),
            _ => match esc {
                None => self.walk_without(cx, seat, [Some(slot), None]),
                Some(skip) => self.walk_without(cx, seat, skip),
            },
        };
        if let Some((h, _)) = mark {
            crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
        }
        walked
    }

    /// `activate::pays_for_life` for the cast being tested, without the cards
    /// it holds back (none outside a hold). The escape exile's cards are the
    /// ones [`Self::hold_back`] chose, from the listing's own walk.
    #[cold]
    #[inline(never)]
    pub(in crate::control::cast) fn pays_held<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        pips: &Pips,
        admit: u128,
    ) -> Result<bool, StepError> {
        let Some(h) = self.yard.as_ref() else {
            return pays_for_life(cx, (seat, [None::<u16>, None]), pips, admit);
        };
        let Some((n, among)) = &h.esc else {
            return pays_for_life(cx, (seat, [Some(h.slot), None]), pips, admit);
        };
        let met = match &self.shared {
            Some((_, m, _)) => Some(m),
            None if self.cells.is_some() => None,
            None => self.met.as_ref(),
        };
        let skip = choose(h.slot, (*n, among), met);
        pays_for_life(cx, (seat, skip), pips, admit)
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
