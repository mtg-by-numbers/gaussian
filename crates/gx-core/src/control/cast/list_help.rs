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
    // Casts by another way or from another zone (CR 601.2b): the casting
    // family's, merged into the printed ones by slot (canonical order). A
    // this-turn cast permission (CR 601.3) is a store mark, not a program
    // fact, so a live row there asks the same listing (one bitmap test when
    // the pool is empty, the hot path of every program without one), and so
    // is an impulse permission or a foretold card (CR 702.143a).
    if cx.env.has_casting
        || cx.env.derive.prog.has_aftermath()
        || cx.env.derive.prog.has_play_permits()
        || crate::marks::any_mark(cx.g, crate::marks::link::CAST_THIS_TURN)
        || origin::exile_permit::any(cx.g)
    {
        return list_both(cx, seat, sink);
    }
    list_printed(cx, seat, sink, None, None);
}

/// [`list`] with the casts by another way or from another zone: those first,
/// held, then the printed ones, which take the held ones in by slot. Out of
/// line, so a listing without such casts makes no room for either.
#[inline(never)]
fn list_both<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    let mut other = Held::new();
    // The player rules the first of the two listings finds serve the second:
    // nothing writes the store between them.
    let mut rules = None;
    if other.fill(|s| origin::list(cx, seat, s, &mut rules)) {
        if list_printed(cx, seat, sink, Some(&mut other), rules.as_ref()) {
            other.flush(u32::MAX, sink);
        }
    } else {
        list_printed(cx, seat, sink, None, rules.as_ref());
        origin::list(cx, seat, sink, &mut rules);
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
) -> bool {
    // 601.2f, 118.7: one copy of the listing for a program with cost
    // modifiers, one for a program with none (one program read).
    // 118.13, 601.2b: likewise for hybrid and Phyrexian pips, read once.
    // A program with casting records has its own copy too (`castable`), so
    // one without them lists with every casting-record test compiled out.
    if cx.env.flex_pips || cx.env.has_casting {
        list_other(cx, seat, sink, held, rules)
    } else if cx.env.derive.prog.has_cost_mods() {
        list_with::<_, _, _, _, true, false, false>(cx, seat, sink, held, None)
    } else {
        list_with::<_, _, _, _, false, false, false>(cx, seat, sink, held, None)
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
) -> bool {
    let mods = cx.env.derive.prog.has_cost_mods();
    match (mods, cx.env.flex_pips, cx.env.has_casting) {
        (false, false, _) => {
            list_with::<_, _, _, _, false, false, true>(cx, seat, sink, held, rules)
        }
        (true, false, _) => list_with::<_, _, _, _, true, false, true>(cx, seat, sink, held, rules),
        (false, true, false) => {
            list_with::<_, _, _, _, false, true, false>(cx, seat, sink, held, rules)
        }
        (true, true, false) => {
            list_with::<_, _, _, _, true, true, false>(cx, seat, sink, held, rules)
        }
        (false, true, true) => {
            list_with::<_, _, _, _, false, true, true>(cx, seat, sink, held, rules)
        }
        (true, true, true) => {
            list_with::<_, _, _, _, true, true, true>(cx, seat, sink, held, rules)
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
) -> bool {
    let mut memo = Listing::<MODS, FLEX>::new();
    if CASTING && let Some(found) = rules {
        memo.sources = Some(*found);
    }
    // A program with no multi-faced card lists exactly as before faces
    // existed: one read of the program fact per listing (11, third build).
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
    while let Some(slot) = walk.pop() {
        if let Some(h) = held.as_deref_mut()
            && !h.flush(code(class::CAST, operand(slot, 0, 0)), sink)
        {
            return false;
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
            return false;
        }
    }
    true
}

impl<const MODS: bool, const FLEX: bool> Listing<MODS, FLEX> {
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

    /// Whether [`sorcery_ok`](Self::sorcery_ok) refuses every sorcery-timed
    /// face of this listing: the window is shut and the program has no rule
    /// that grants flash, so there is no permission to look for.
    #[inline]
    pub(super) fn sorcery_shut<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> bool {
        self.window(cx, seat) == (false, false)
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
            None => *self.window.insert((
                header_byte(cx.g, offset_of!(SeatHeader, active)) == seat
                    && stack_empty(cx.g)
                    && main_phase(cx.g),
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
    if let Ok(true) = super::super::activate::potential_cells_only(cx, seat, &mut cells) {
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
    let ok = memo.pays(&t, admit)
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
