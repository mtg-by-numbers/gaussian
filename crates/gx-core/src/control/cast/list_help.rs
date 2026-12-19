//! `gx-core::control::cast::list_help`: priority cast listing and slot-order
//! merge helpers (CR 601.2b, 903.8, 716.3d).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use gx_prog::spell::{Pips, Spell};

use super::super::player_rules::{self, Sources};
use super::super::{Ctx, GameStore, StepError, commander};
use core::mem::offset_of;

use gx_state::store::d13_multiplayer::SeatHeader;

use super::EMPTY_SUPPLY;
use super::{
    Listing, SlotWalk, castable_in, convoke, faces, flash, header_byte, main_phase, operand,
    origin, stack_empty,
};
use crate::legal::{Held, Sink, class, code};
use crate::mana;

/// Appends `seat`'s cast actions, `code(CAST, operand(slot, face, mode))`
/// ascending, to a priority decision's list (05: `legal` lists from
/// `cast_cand`; this direct scan stands in until it is built). One walk in
/// slot order over the hand, the seat's commanders in the command zone
/// (903.8) and, with faces, its cards on an adventure in exile (716.3d):
/// the codes ascend across zones (B-F17), every card is offered however
/// large the hand (audit W4B-12), and each slot is visited once (B-F52).
pub fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    list_opt(cx, seat, sink, None);
}

/// [`list`] sharing a caller-owned [`Afford`](super::super::activate::Afford)
/// potential cache across listings on the same board.
pub(in crate::control) fn list_with_afford<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    af: &mut super::super::activate::Afford,
) {
    list_opt(cx, seat, sink, Some(af));
}

#[inline(always)]
fn list_opt<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    af: Option<&mut super::super::activate::Afford>,
) {
    if cx.env.has_casting
        || cx.env.derive.prog.has_aftermath()
        || cx.env.derive.prog.has_play_permits()
        || origin::turn_permit::any(cx.g, cx.env.derive.prog, seat)
        || origin::exile_permit::any(cx.g)
    {
        return list_both(cx, seat, sink, af);
    }
    list_printed(cx, seat, sink, None, None, af);
}

/// [`list`] with the casts by another way or from another zone: those first,
/// held, then the printed ones, which take the held ones in by slot. Out of
/// line, so a listing without such casts makes no room for either.
#[inline(never)]
fn list_both<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    mut af: Option<&mut super::super::activate::Afford>,
) {
    let mut other = Held::new();
    // The player rules the first of the two listings finds serve the second:
    // nothing writes the store between them.
    let mut rules = None;
    if other.fill(|s| origin::list(cx, seat, s, &mut rules, af.as_deref_mut())) {
        if list_printed(cx, seat, sink, Some(&mut other), rules.as_ref(), af) {
            other.flush(u32::MAX, sink);
        }
    } else {
        list_printed(cx, seat, sink, None, rules.as_ref(), af.as_deref_mut());
        origin::list(cx, seat, sink, &mut rules, af);
    }
}

/// The printed casts of [`list`], merged with the `held` ones; false when the
/// sink takes no more. `rules` is what the first listing found: only the copies
/// for a program with casting records take it over (nearly every real deck has
/// such a card), so the others stay the code they were and walk for themselves.
#[inline(always)]
fn list_printed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    held: Option<&mut Held>,
    rules: Option<&Sources>,
    af: Option<&mut super::super::activate::Afford>,
) -> bool {
    if cx.env.flex_pips || cx.env.has_casting {
        list_other(cx, seat, sink, held, rules, af)
    } else if cx.env.derive.prog.has_cost_mods() {
        list_with::<_, _, _, _, true, false, false>(cx, seat, sink, held, None, af)
    } else {
        list_with::<_, _, _, _, false, false, false>(cx, seat, sink, held, None, None)
    }
}

/// [`list`] for a program with hybrid or Phyrexian pips, or with casting
/// records: out of line, so the ordinary listing is the code it was before
/// they existed.
#[inline(never)]
fn list_other<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    held: Option<&mut Held>,
    rules: Option<&Sources>,
    af: Option<&mut super::super::activate::Afford>,
) -> bool {
    let mods = cx.env.derive.prog.has_cost_mods();
    match (mods, cx.env.flex_pips, cx.env.has_casting) {
        (false, false, _) => {
            list_with::<_, _, _, _, false, false, true>(cx, seat, sink, held, rules, af)
        }
        (true, false, _) => {
            list_with::<_, _, _, _, true, false, true>(cx, seat, sink, held, rules, af)
        }
        (false, true, false) => {
            list_with::<_, _, _, _, false, true, false>(cx, seat, sink, held, rules, af)
        }
        (true, true, false) => {
            list_with::<_, _, _, _, true, true, false>(cx, seat, sink, held, rules, af)
        }
        (false, true, true) => {
            list_with::<_, _, _, _, false, true, true>(cx, seat, sink, held, rules, af)
        }
        (true, true, true) => {
            list_with::<_, _, _, _, true, true, true>(cx, seat, sink, held, rules, af)
        }
    }
}

/// [`list`] over a fresh [`Listing`].
#[inline(never)]
fn list_with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    mut held: Option<&mut Held>,
    rules: Option<&Sources>,
    mut af: Option<&mut super::super::activate::Afford>,
) -> bool {
    let mut memo = Listing::<MODS, FLEX>::new();
    if CASTING && let Some(found) = rules {
        memo.sources = Some(*found);
    }
    let faced = cx.env.derive.prog.features().faces;
    let mut walk = SlotWalk::empty();
    walk.add_hand(cx.g, seat);
    let mut command = commander::next_in_command(cx.g, seat, None);
    while let Some(c) = command {
        walk.insert(c);
        command = commander::next_in_command(cx.g, seat, Some(c));
    }
    if faced {
        faces::adventures(cx.g, seat, &mut walk);
    }
    if (MODS || FLEX || CASTING)
        && let Some(af) = af.as_deref_mut()
    {
        memo.take_afford(af);
    }
    let mut ok = true;
    while let Some(slot) = walk.pop() {
        if let Some(h) = held.as_deref_mut()
            && !h.flush(code(class::CAST, operand(slot, 0, 0)), sink)
        {
            ok = false;
            break;
        }
        let more = if faced && !CASTING {
            faces::list_card_lean::<_, _, _, _, MODS, FLEX>(cx, seat, slot, sink, &mut memo)
        } else if faced {
            faces::list_card::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, sink, &mut memo)
        } else {
            !castable_in::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, 0, &mut memo)
                .unwrap_or(false)
                || sink.push(code(class::CAST, operand(slot, 0, 0)))
        };
        if !more {
            ok = false;
            break;
        }
    }
    if (MODS || FLEX || CASTING)
        && let Some(af) = af
    {
        memo.return_afford(af);
    }
    ok
}

impl<const MODS: bool, const FLEX: bool> Listing<MODS, FLEX> {
    #[cold]
    #[inline(never)]
    pub(super) fn take_afford(&mut self, af: &mut super::super::activate::Afford) {
        if af.plain.is_some() {
            self.plain = af.plain.take();
        }
        if let Some((pot, met, exact)) = af.take_pot() {
            self.full = Some(pot);
            self.met = Some(met);
            self.exact = exact;
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn return_afford(&mut self, af: &mut super::super::activate::Afford) {
        if self.plain.is_some() {
            af.plain = self.plain.take();
        }
        if self.met.is_some()
            && let (Some(pot), Some(met)) = (self.full.take(), self.met.take())
        {
            af.put_pot(pot, met, self.exact);
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn fill_pot_full<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<(), StepError> {
        let approx = cx.env.mana_approx;
        let s = self
            .full
            .insert(mana::Supply::of([0; gx_state::event::mana::CELLS]));
        let met = self.met.insert(super::super::activate::Met::new());
        let plain = self
            .plain
            .get_or_insert_with(super::super::activate::PlainMemo::new);
        super::super::activate::try_potential_met(cx, seat, s, met, Some(plain))?;
        self.exact = super::super::activate::Afford::exact_of(s, approx, cx.env.mana_approx);
        if self.yard.is_some() {
            self.hold_back(cx, seat)?;
        }
        Ok(())
    }

    /// Holds the graveyard card in `slot` back from the cost legs of `seat`'s
    /// mana abilities while its cast is tested: it is on the stack before any
    /// mana ability is activated or cost paid (CR 601.2a, 601.2g-h, 118.3).
    /// [`Self::release`] gives the listing its own potential back.
    #[inline]
    pub(super) fn hold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
    ) -> Result<(), StepError> {
        self.yard = Some(slot);
        self.hold_back(cx, seat)
    }

    /// Puts a walk of `seat`'s potential without the held card (`yard`) in
    /// place of the listing's own one, when that walk is filled and some mana
    /// ability's cost leg looked at the card ([`Met::took_slot`]): else the
    /// supply without the card is the same one, and nothing is walked.
    ///
    /// [`Met::took_slot`]: super::super::activate::Met::took_slot
    #[cold]
    #[inline(never)]
    fn hold_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<(), StepError> {
        let Some(slot) = self.yard else {
            return Ok(());
        };
        // The wrong engine (point `yard-cast-card-pays-mana`) lets a mana
        // ability's cost exile the very card being cast.
        if self.shared.is_some()
            || self.cells.is_some()
            || !self.met.as_ref().is_some_and(|m| m.took_slot(slot))
            || gx_state::mutant::on("yard-cast-card-pays-mana")
        {
            return Ok(());
        }
        let approx = cx.env.mana_approx;
        let mut s = mana::Supply::of([0; gx_state::event::mana::CELLS]);
        let mut met = super::super::activate::Met::new();
        super::super::activate::try_potential_into_without_life(
            cx,
            seat,
            ([Some(slot), None], None, None),
            (0, 0),
            (&mut s, Some(&mut met), self.plain.as_mut()),
        )?;
        let exact = super::super::activate::Afford::exact_of(&s, approx, cx.env.mana_approx);
        if let (Some(pot), Some(m)) = (self.full.replace(s), self.met.replace(met)) {
            self.shared = Some((pot, m, core::mem::replace(&mut self.exact, exact)));
        }
        Ok(())
    }

    /// Ends [`Self::hold`]: the listing's own potential is back in place.
    #[inline]
    pub(super) fn release(&mut self) {
        self.yard = None;
        if let Some((pot, met, exact)) = self.shared.take() {
            (self.full, self.met, self.exact) = (Some(pot), Some(met), exact);
        }
    }
    /// Whether `seat` may cast face `face` of `card`, a sorcery-timed spell
    /// without printed flash, now (CR 307.5, 117.1a, 601.3e, 702.8a): its own
    /// main phase with an empty stack, or a permission ([`flash::ok_from`]).
    /// The window (active seat, stack, step) and the program's
    /// `has_player_rules` are read once per listing: nothing in a listing
    /// writes the store, and a program fact does not change, so each later
    /// card reads what the first one did. A permission is looked for exactly
    /// when the window is shut and the program has player rules, the only case
    /// in which there can be one, in the listing's own [`sources`](Self::sources).
    #[inline]
    pub(super) fn sorcery_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        card_face: (u16, u8),
    ) -> Result<bool, StepError> {
        let (open, rules) = self.window(cx, seat);
        if open || !rules {
            return Ok(open);
        }
        self.flash_ok(cx, seat, card_face)
    }

    /// Whether a permission covers the card outside the window. Out of line, so
    /// that the common answers above stay inlined in the listing.
    #[inline(never)]
    fn flash_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        card_face: (u16, u8),
    ) -> Result<bool, StepError> {
        let found = self.sources(cx, seat)?;
        flash::ok_from(cx, found, seat, card_face)
    }

    /// The permanents whose player rules `seat` has, walked for on the first
    /// ask and kept: nothing in a listing writes the store, so each later card
    /// would find the same ones. A stalled pull keeps nothing.
    #[inline]
    pub(super) fn sources<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<&Sources, StepError> {
        match &mut self.sources {
            Some(found) => Ok(found),
            none => Ok(none.insert(player_rules::sources(cx, seat)?)),
        }
    }

    #[inline]
    pub(super) fn sorcery_shut<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> bool {
        let (open, rules) = self.window(cx, seat);
        if open {
            return false;
        }
        !rules || ((MODS || FLEX) && self.sources_empty(cx, seat))
    }

    #[cold]
    #[inline(never)]
    fn sources_empty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> bool {
        self.sources(cx, seat).is_ok_and(Sources::is_empty)
    }

    /// The window (active seat, stack, step) and `has_flash_for`, read
    /// on the listing's first ask and kept: nothing in a listing writes them.
    #[inline]
    fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> (bool, bool) {
        match self.window {
            Some(w) => w,
            // Engine point (CR 117.1a, 301.1, 302.1, 303.1): a spell that is
            // not an instant may be cast whenever its caster has priority.
            None => *self.window.insert((
                (header_byte(cx.g, offset_of!(SeatHeader, active)) == seat
                    && stack_empty(cx.g)
                    && main_phase(cx.g))
                    || gx_state::mutant::on("non-instant-any-time"),
                cx.env.derive.prog.has_flash_for(),
            )),
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn supply(&mut self) -> &mana::Supply {
        if self.full.is_none() {
            let c = self
                .cells
                .take()
                .unwrap_or([0; gx_state::event::mana::CELLS]);
            self.full = Some(mana::Supply::of(c));
        }
        self.full.as_ref().unwrap_or(&EMPTY_SUPPLY)
    }
}

/// Whether the listing holds its potential, trying the cells-only walk once
/// first when it does not, so that [`pay_first`] can run before any target
/// search. Only the cells-only walk is tried here, never the full one: it
/// moves no counter (`env.mana_approx` counts only in the full walk), and it
/// is tried only while `SbaCand` (with `Ce` and `Chars`, its closure) is
/// fresh, as the priority listing's pull leaves it, so its pulls of those
/// views do nothing; it pulls `TrigIndex` only for a program with mana
/// triggers, for which it returns at once, and nothing in the listing writes
/// the store. Should it fail or need the full walk anyway, nothing is kept and
/// the listing goes on as before: targets first, then `fill_pot` (which walks
/// the cells again, then the full potential), so the full walk runs, and
/// counts, exactly where it did.
#[inline]
pub(super) fn cells_first<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    x: bool,
) -> bool {
    // An {X} spell is priced by its target search (`feasible_priced`, CR
    // 601.2f), so it must search before it pays: it never pays first.
    if x {
        return false;
    }
    if memo.has_pot() || memo.tried {
        return memo.has_pot();
    }
    // Only over fresh views: then the walk's pulls of them change nothing.
    if !gx_view::derive::fresh_or_answered(&*cx.d, gx_view::derive::ViewId::SbaCand) {
        return false;
    }
    memo.tried = true;
    let mut cells = [0u32; gx_state::event::mana::CELLS];
    let plain = if MODS || FLEX {
        memo.plain.as_mut()
    } else {
        None
    };
    if let Ok(true) = super::super::activate::potential_cells_only(cx, seat, &mut cells, plain) {
        memo.cells = Some(cells);
    }
    memo.has_pot()
}

/// The plain path's test once the listing holds its potential, for a spell
/// with no {X} (for one, `feasible_priced` is `targets_feasible`): the pay test
/// first, a few compares, then the target search, which walks zones. The
/// answer is the conjunction [`castable_card`](super::castable_card) computes
/// in the other order: the pay test reads the seat's potential, the card and
/// face (never the slot or a target), the target search reads no pay state,
/// and an error from either lists nothing (the listing's `unwrap_or(false)`).
/// [`pays_plain`] keeps the pay answer in `memo.paid` for a later copy, as the other
/// order keeps it.
#[inline(always)]
pub(super) fn pay_first<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    let red = origin::listed_reduction(cx, seat, slot, (card, face))?;
    let ok = pays_plain(cx, memo, seat, (card, face), spell, &red)?;
    if !ok {
        return Ok(false);
    }
    let skip = origin::alt_skip::<CASTING>(cx.env.derive.prog, (card, face), spell);
    if CASTING && skip != 0 {
        return super::candidates::targets_skip(cx, spell, slot, seat, skip);
    }
    super::candidates::targets_feasible(cx, spell, slot, seat)
}

/// The plain path's pay test against the listing's filled potential: the
/// locked total (with the card's own reduction `red`) is payable under the
/// card's admission mask, or by convoke when the program casts by other ways.
/// Reads the card and face, never the slot, and keeps the answer in
/// `memo.paid` for a later copy of the same card and face.
#[inline(always)]
pub(super) fn pays_plain<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (card, face): (u16, u8),
    spell: &Spell<'_>,
    red: &Pips,
) -> Result<bool, StepError> {
    let admit = super::super::admit::listing_spell(cx, (card, face), None);
    let t = super::locked_total(spell, red);
    let ok = memo.pays_at(cx, seat, &t, admit)?
        || (cx.env.has_casting
            && convoke::pays_slow(cx, seat, (card, face), memo.supply(), &t, admit)?);
    memo.paid = Some((card, face, ok));
    Ok(ok)
}

/// [`castable_card`](super::castable_card) for another copy of the card and
/// face whose answer the listing holds (CR 601.2c): `ok` is that answer and
/// whether the copy may be cast from where it lies. False when either is not;
/// true at once when the listing has found the spell's targets players only
/// (`Listing::seats_only`, [`super::candidates::seats_only`]), which reads the
/// program alone; else the target search for this slot
/// ([`super::candidates::targets_feasible`]).
#[inline]
pub(super) fn copy_again<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    ok: bool,
) -> Result<bool, StepError> {
    if !ok {
        return Ok(false);
    }
    if memo.seats_only == Some((card, face)) {
        return Ok(true);
    }
    let prog = cx.env.derive.prog;
    let Some(read) = prog.spell(card, face) else {
        return Ok(false);
    };
    let spell = super::fused_cost::listing(prog, card, face, &read).unwrap_or(read);
    if super::candidates::seats_only(&spell) {
        memo.seats_only = Some((card, face));
        return Ok(true);
    }
    if CASTING {
        let skip = origin::inactive_alt_mask_for(prog, card, face, false);
        if skip != 0 {
            return super::candidates::targets_skip(cx, &spell, slot, seat, skip);
        }
    }
    super::candidates::targets_feasible(cx, &spell, slot, seat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{Env, StoreRng, activate::Afford, game};
    use gx_prog::casting::{Casting, flag as cf};
    use gx_prog::op::{assemble, d02_ir_program_filters::Op};
    use gx_prog::spell::{Ability, Spell, Timing};
    use gx_state::event::{Event, mana as unit};
    use gx_state::journal::Undo;
    use gx_state::zone::{self, Cause, Pos, pack_dest};
    use gx_state::{rng::Xoshiro256, scratch::n2::Scratch, store::n2};
    use gx_view::ce::part::{Face, Part, Program, Static};

    const U_WORD: [u32; 1] = [unit::word(unit::key(0, 1, unit::GENERIC), 1)];
    const FB: [Casting; 1] = [Casting {
        flags: cf::FLASHBACK,
        pips: [0, 1, 0, 0, 0, 0, 0, 1],
        ..Casting::NONE
    }];

    struct Book([Op; 3]);
    impl Program for Book {
        fn face(&self, _: u16, _: u8) -> Face {
            Face::default()
        }
        fn statics(&self, _: u16, _: u8) -> &[Static] {
            &[]
        }
        fn part(&self, _: u16, _: u8) -> Option<Part> {
            None
        }
        fn has_casting(&self) -> bool {
            true
        }
        fn features(&self) -> gx_view::ce::part::features::Features {
            gx_view::ce::part::features::Features {
                flex_mana: true,
                ..gx_view::ce::part::features::Features::NONE
            }
        }
        fn casting(&self, c: u16, f: u8) -> &[Casting] {
            if (c, f) == (2, 0) { &FB } else { &[] }
        }
        fn spell(&self, c: u16, f: u8) -> Option<Spell<'_>> {
            (f == 0 && (c == 2 || c == 3)).then_some(Spell {
                cost: [0, 1, 0, 0, 0, 0, 0, 0],
                timing: Timing::Instant,
                routine: c,
                ..Spell::EMPTY
            })
        }
        fn ability(&self, c: u16, f: u8, i: u8) -> Option<Ability<'_>> {
            (c == 1 && f == 0 && i == 0).then_some(Ability {
                mana: true,
                tap: true,
                effect: Spell {
                    ops: &self.0,
                    consts: &U_WORD,
                    routine: 10,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            })
        }
        fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
            (r == 10).then(|| self.ability(1, 0, 0)).flatten()
        }
    }

    #[test]
    fn origin_list_shares_afford_and_matches_unshared_listing() {
        let mut ops = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut ops).unwrap();
        let book = Book(ops);
        let (mut g, mut d, mut x) = (n2::Store::EMPTY, n2::Derived::ZERO, Scratch::ZERO);
        g.set_rng(&Xoshiro256::from_seed(11));
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &book, &mut x);
        let mut cx = Ctx::<Undo, (), n2::Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        let deck = [1u16; 20];
        let setup = game::Setup {
            decks: &[&deck[..]; 2],
            life: 20,
            format: 0,
        };
        game::start_with(&mut cx, &setup, game::Options { autopay: false }).unwrap();
        let place = |cx: &mut Ctx<'_, '_, Undo, (), n2::Store, StoreRng>, s: u32, c: u16, z: u8| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, s, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(u32::from(c));
            let o = cx.emit_with(&ev, &[]).unwrap();
            let sl = &mut cx.g.slots[usize::from(o.slot)];
            sl.set_controller(0);
            sl.status &= !zone::status::SICK;
        };
        let run = |cx: &mut Ctx<'_, '_, Undo, (), n2::Store, StoreRng>, af: Option<&mut Afford>| {
            let mut buf = [0u32; 8];
            let n = {
                let mut sink = Sink::all(&mut buf);
                match af {
                    Some(a) => list_with_afford(cx, 0, &mut sink, a),
                    None => list(cx, 0, &mut sink),
                }
                sink.count() as usize
            };
            (buf, n)
        };
        place(&mut cx, 160, 1, zone::battlefield(2));
        place(&mut cx, 161, 2, zone::graveyard(0));
        place(&mut cx, 162, 3, zone::hand(0));

        let (p1, pn1) = run(&mut cx, None);
        let mut af = Afford::new();
        let (s1, sn1) = run(&mut cx, Some(&mut af));
        assert_eq!(&s1[..sn1], &p1[..pn1]);
        assert_eq!(&s1[..sn1], &[code(class::CAST, operand(162, 0, 0))]);
        assert!(
            af.take_pot().is_some(),
            "origin/list_with_afford caches pot"
        );

        place(&mut cx, 163, 1, zone::battlefield(2));
        let (p2, pn2) = run(&mut cx, None);
        let mut af2 = Afford::new();
        let (c2, cn2) = run(&mut cx, Some(&mut af2));
        let (w2, wn2) = run(&mut cx, Some(&mut af2));
        assert_eq!(&c2[..cn2], &p2[..pn2]);
        assert_eq!(&w2[..wn2], &p2[..pn2]);
        assert_eq!(
            &c2[..cn2],
            &[
                code(class::CAST, operand(161, 0, origin::FLASHBACK)),
                code(class::CAST, operand(162, 0, 0))
            ]
        );
    }
}
