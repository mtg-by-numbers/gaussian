//! `gx-core::control::cast::castable`: one card's listing test (CR 601.2,
//! 117.1a, 307.5): the printed checks, timing, targets and a payable total,
//! inlined into the priority listing (`list_help::list_with`). A program
//! with casting records lists through its own copy that, for a face with
//! records, also reads them and falls back to an alternative cost
//! (`origin::alt_cast`); a face without records, and every other program,
//! lists with those tests compiled out.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::Timing;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, GameStore, StepError, admit, commander};
use super::on_stack;
use super::{
    Listing, UNCASTABLE, candidates, costmods, flash_for, flex, fused_cost, kick, legend,
    list_help, locked_total, mode_cost, origin, required_cost, stack_empty, total, turn_bound,
    twice,
};

/// [`castable_in`](super::castable_in) for a card already read: `at` is its
/// card id and whether its seat may cast it from where it is (a hand, or an
/// adventure in exile, CR 716.3d), so a listing reads the slot once per card.
/// `CASTING` is whether the program has casting records: the listing has a
/// copy for each (`list_help::list_other`), so a program without them runs
/// [`printed`] with every casting-record test compiled out and a card in hand
/// pays nothing for them. In a program with records, a face without any
/// ([`records`]) takes that same lean path, so only a face with records pays
/// for their tests (#2523).
///
/// What the mana is for is this cast while it is tested ([`Listing::ask_for`]): its
/// card, still in the hand, and the hand cards its cost takes pay for no mana
/// ability (CR 601.2a, 601.2h).
#[inline(always)]
pub(super) fn castable_card<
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
    slot: u16,
    at: (u16, bool),
    face: u8,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    // Another copy in hand of a face that cannot be paid for is no more castable:
    // nothing is asked for it. Once a leg looked at the hand, or in a program with
    // other ways to cast a face, each copy is asked about.
    // The same where restricted mana may pay for one copy alone (CR 106.6).
    let alike = !CASTING && at.1 && !cx.env.mana_by_copy;
    if alike && !memo.legs_looked() && memo.get_paid(at.0, face) == Some(false) {
        return Ok(false);
    }
    let was = memo.ask_for(cx, seat, slot, face)?;
    let ok = card_test::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, at, face, memo);
    memo.asked_for(cx, was);
    ok
}

/// [`castable_card`]'s test, against the potential `memo` holds now.
#[inline(always)]
fn card_test<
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
    slot: u16,
    at: (u16, bool),
    face: u8,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let (card, in_hand) = at;
    // Engine point (CR 712.8c): a modal card's back face is judged by its front.
    let face = if face == 1
        && gx_state::mutant::on("castable-judges-front-face")
        && cx.env.derive.prog.layout(card) == gx_view::ce::part::layout::MODAL
    {
        0
    } else {
        face
    };
    // Engine point (CR 721.3a): an Omen's inset is judged by the card's own face.
    let face = if face == 1
        && gx_state::mutant::on("omen-castable-judges-card")
        && cx.env.derive.prog.layout(card) == gx_view::ce::part::layout::OMEN
    {
        0
    } else {
        face
    };
    // 903.8: a commander its owner may cast from the command zone.
    let command = !in_hand && commander::from_command(cx.g, seat, slot);
    // The printed checks and locked total depend only on (card, face) and the
    // board (fixed within a listing), so a second copy in hand reuses the previous
    // answer, before the program read, and re-checks only what its slot can change.
    // `lean`: the casting-record tests do not apply, for a program without
    // casting records or a face without any (one program read, #2523).
    let mut lean = !CASTING;
    let ok = if let Some(ok) = memo.answered(command || cx.env.mana_by_copy, (card, face)) {
        list_help::copy_again::<_, _, _, _, MODS, FLEX, CASTING>(
            cx,
            memo,
            seat,
            (slot, card, face),
            ok && in_hand,
        )?
    } else if lean || !records(cx, card, face) {
        lean = true;
        // CR 118.3: what its cost takes, or one mana ability, is no mana for it too.
        printed::<J, L, G, C, MODS, FLEX, false>(cx, seat, slot, at, (face, 0), memo, command)?
            && !((memo.legs_looked()
                || memo.helped
                || memo.met.as_ref().is_some_and(|m| m.life_tight))
                && twice::counted(cx, memo, seat, (slot, card, face), 0))
    } else {
        let id = (seat, slot, card, face);
        required_cost::any_way(cx, memo, id, |cx, memo, way| {
            let way_of = (face, way);
            Ok(
                printed::<J, L, G, C, MODS, FLEX, true>(cx, seat, slot, at, way_of, memo, command)?
                    && !twice::counted(cx, memo, seat, (slot, card, face), way),
            )
        })?
    };
    // CR 601.2b, 702.33d, 118.9: failing that, a kicked cast (for a spell
    // with unkicked-only targets) or an alternative cost, which a rule can give to a face with no
    // record of its own.
    if ok || !CASTING {
        return Ok(ok);
    }
    let given = origin::ruled::any(cx.env.derive.prog);
    if lean && !given {
        return Ok(false);
    }
    Ok(kick::castable(cx, seat, slot, at, face, memo)?
        || origin::alt_cast::alt_castable(cx, seat, slot, at, face, memo, (false, true, given))?)
}

/// [`castable_in`](super::castable_in) for one card outside a listing
/// ([`super::castable`]): once some activation condition was read
/// (`Env::cond_read`, sticky), a card in a hand is tested again with it on the
/// stack ([`one_moved`]), as the listing tests it again (`list_help::hold`,
/// CR 601.2a, 601.2g).
#[inline(always)]
pub(super) fn one_listing<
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
    slot: u16,
    face: u8,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let ok = super::castable_in::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, face, memo)?;
    if !cx.env.cond_read {
        return Ok(ok);
    }
    one_moved::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, (slot, face), memo, ok)
}

/// [`one_listing`]'s test again, against a walk with the card in `slot` on
/// the stack ([`Listing::hold_moved`]), when the full walk reads an activation
/// condition (`Met::cond`); `ok` is the answer without the move, kept for a
/// card not in a hand or a walk that reads none.
#[cold]
#[inline(never)]
fn one_moved<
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
    (slot, face): (u16, u8),
    memo: &mut Listing<MODS, FLEX>,
    ok: bool,
) -> Result<bool, StepError> {
    let (card, in_hand, _) = super::faces::read_card(cx.g, seat, slot);
    if !in_hand {
        return Ok(ok);
    }
    if memo.met.is_none() {
        memo.cells = None;
        memo.fill_pot_full(cx, seat)?;
    }
    if !memo.met.as_ref().is_some_and(|m| m.cond) {
        return Ok(ok);
    }
    let wide = memo.moved_differs(cx, seat);
    let again = match memo.hold_moved(cx, seat, slot, wide) {
        Ok(true) => {
            memo.clear_paid();
            // `castable_in`'s test, not a call of it, which stays inlined in the listing.
            castable_card::<_, _, _, _, MODS, FLEX, CASTING>(
                cx,
                seat,
                slot,
                (card, true),
                face,
                memo,
            )
        }
        Ok(false) => Ok(ok),
        Err(e) => Err(e),
    };
    memo.release();
    again
}

/// What `spell` costs as a commander's cast from the command zone, the card in `slot`, less `red`, its own reduction: the
/// tax is an increase, so what the spell takes off its price comes off it too (CR 601.2f, 903.8).
pub(super) fn taxed_total<G: GameStore>(
    g: &mut G,
    slot: u16,
    spell: &gx_prog::spell::Spell<'_>,
    red: &gx_prog::spell::Pips,
) -> gx_prog::spell::Pips {
    let tax = commander::tax(g, slot);
    // Engine point (CR 601.2f, 903.8): wrong, the tax is added to what is left.
    if gx_state::mutant::on("command-tax-past-the-reduction") {
        return total::with_generic(locked_total(spell, red), tax);
    }
    let more = total::with_generic([0; 8], tax);
    crate::cost::total(&spell.cost, &[spell.additional], &more, red)
}

/// Whether the listing pays a commander's cast from the command zone, `cost` with its tax in it (CR 903.8).
#[inline]
fn pays_taxed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    cost: gx_prog::spell::Pips,
) -> Result<bool, StepError> {
    // One flag-gated admission mask read (0 with no restricted mana, #791).
    let admit = admit::spell_to_be(cx, seat, (slot, card, face), None);
    let any = origin::top_permit::listed(cx, memo, seat, (slot, card, face))?;
    let admit = admit | any.admit();
    list_help::pays_helped(cx, memo, seat, (slot, card, face), &cost, admit)
}

/// Whether an X can be paid for a spell with `{X}` where what restricted mana pays for differs with X
/// (CR 106.6, 202.3e): it can be payable at a higher X alone. `None` where nothing differs.
#[cold]
#[inline(never)]
fn each_x<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    spell: &gx_prog::spell::Spell<'_>,
    (command, casting): (bool, bool),
) -> Result<Option<bool>, StepError> {
    let opt = costmods::PayOpt {
        command,
        ..costmods::PayOpt::PRINTED
    };
    let how = (opt, None, casting);
    costmods::by_x::listed(cx, memo, seat, (slot, card, face), spell, how)
}

/// The cost-modifier listing's pay test for a spell (601.2f, 118.7): the total is
/// the battlefield's.
#[inline(always)]
fn mods_pays<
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
    (seat, slot, card, face): (u8, u16, u16, u8),
    spell: &gx_prog::spell::Spell<'_>,
    command: bool,
) -> Result<bool, StepError> {
    let opt = costmods::PayOpt {
        command,
        ..costmods::PayOpt::PRINTED
    };
    let how = (opt, CASTING);
    let ok = costmods::pays_listed(cx, memo, seat, (slot, card, face), spell, how)?;
    // CR 601.2c, 601.2f, 601.2h: a target it needs may add a cost that cannot be paid.
    let who = (seat, slot, card, face);
    let way = costmods::taxed::Way {
        command,
        ..costmods::taxed::Way::PRINTED
    };
    if ok && costmods::taxed::listing_refuses(cx, memo, who, spell, way)? {
        // A commander's cast pays its tax too: its answer is its own.
        if !command && memo.get_paid(card, face) == Some(true) {
            memo.note_paid(card, face, false);
        }
        return Ok(false);
    }
    Ok(ok)
}

/// Whether face `face` of `card` has casting records (CR 601.2b) or modes with
/// a cost of their own ([`mode_cost::face`]; CR 700.2h): one
/// program read per card, so a face without them takes the listing's lean
/// path (#2523). The record tests the full path asks (a turn bound, a
/// flash-for surcharge, a required cost, an alternative cost) each read only
/// this face's records, so a face without any answers the same either way.
#[inline(always)]
fn records<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    card: u16,
    face: u8,
) -> bool {
    cx.env
        .derive
        .prog
        .casting(card, face)
        .iter()
        .any(|c| !c.splice())
        || (cx.env.has_mode_costs && mode_cost::face(cx.env.derive.prog, card, face))
}

#[inline(always)]
fn unaffordable_targeted<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &gx_prog::spell::Spell<'_>,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    if spell.x != 0
        || spell.targets.is_empty()
        || cx.env.restricted_mana
        || (FLEX && !cx.env.derive.prog.flex_pips(card, face).is_empty())
    {
        return false;
    }
    if MODS && memo.active.is_none() {
        costmods::Active::collect_if_ok(cx, seat, &mut memo.active);
    }
    if (!MODS || memo.active.as_ref().is_some_and(costmods::Active::is_empty))
        && (memo.has_pot() || list_help::cells_first(cx, memo, seat, false))
        && memo.exact
    {
        let Ok(any) = origin::top_permit::listed(cx, memo, seat, (slot, card, face)) else {
            return false;
        };
        let (t, admit) = (locked_total(spell, &[0; 8]), any.admit());
        // A walk for this payment alone may still pay (`Listing::pays_at`).
        if !memo.pays(&t, admit)
            && memo.met.as_ref().is_none_or(|m| !m.walks_again())
            && !memo.worth(cx, (&t, admit))
        {
            memo.note_paid(card, face, false);
            return true;
        }
    }
    false
}

/// The printed cast's test for a card no earlier copy answered (CR 601.2,
/// 117.1a, 307.5); `command` is whether it is cast from the command zone
/// (CR 903.8), and `way` the way a choice of costs is paid. `CASTING` is whether
/// the face has casting records, the only case in which a turn bound,
/// a flash-for surcharge or a required cost can apply; without them those
/// tests and the spell copies they make are not compiled in.
#[inline(always)]
fn printed<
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
    slot: u16,
    at: (u16, bool),
    (face, way): (u8, u8),
    memo: &mut Listing<MODS, FLEX>,
    command: bool,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let (card, in_hand) = at;
    if !in_hand && !command {
        return Ok(false);
    }
    // 307.5, 117.1a, 702.8a: a sorcery-timed face without printed flash in a
    // shut window is refused below whatever else holds, unless it is a
    // legendary instant or sorcery (205.4e's test comes first and may stall).
    // Without casting records nothing else can open the window, so the
    // listing refuses it here, before the spell read. Pure lands and no-cost
    // faces without casting records are also uncastable before reading the spell.
    let printed = prog.face(card, face);
    if !CASTING && face_refused_early(cx, seat, &printed, memo) {
        return Ok(false);
    }
    let read = prog.spell(card, face); // read in place; the pricing path copies it
    let Some(spell) = read.as_ref() else {
        return Ok(false);
    };
    let swapped = fused_cost::listing(prog, card, face, spell);
    let spell = swapped.as_ref().unwrap_or(spell);
    // CR 601.3, 117.1a: a face's turn bound refuses the cast until the seat's
    // own turns begun reach it. Only a face with records reaches the record read,
    // after the timing test when that is exact (`turn_bound::late`).
    let late = CASTING && turn_bound::late(cx);
    // 305.9, 311.2..315.3, 118.6, 205.4e: no-cost, uncastable, or legendary spell without a legend.
    if CASTING && !late && turn_bound::refuses(cx, memo, (seat, slot), (card, face))? {
        return Ok(false);
    }
    if (printed.no_cost && !unpayable_read_payable(spell))
        || (printed.types & UNCASTABLE != 0 && !land_and_more(printed.types))
        || !legend::legendary_allowed(cx, seat, printed.types, printed.supertypes)?
    {
        return Ok(false);
    }
    // CR 601.3c: a card's own flash-for permission prices its surcharge in.
    let (who, mut ff) = ((seat, slot), None);
    // 307.5, 117.1a, 702.8a: sorcery timing unless flash on printed face.
    if ((spell.timing == Timing::Sorcery && !battle_at_instant(printed.types))
        || kindred_is_sorcery(printed.types))
        && (printed.keywords & gx_view::chars::kw::FLASH == 0 || flash_needs_empty_stack(cx))
        && !flash_for::timely(cx, memo, who, (card, face), (CASTING, spell), &mut ff)?
    {
        return Ok(false);
    }
    let spell = ff.as_ref().unwrap_or(spell);
    if CASTING && late && turn_bound::refuses(cx, memo, (seat, slot), (card, face))? {
        return Ok(false);
    }
    // CR 601.2b, 118.3, 118.8: a required cost nothing can pay is no cast.
    let (mut own, mut tap, id) = (None, None, (seat, slot, card, face));
    if CASTING && !required_cost::listed(cx, id, (spell, way), (&mut own, &mut tap, None))? {
        return Ok(false);
    }
    let spell = own.as_ref().unwrap_or(spell);
    let at = (slot, card, face);
    let modal = CASTING && spell.modes != 0;
    if modal && let Some(ok) = mode_cost::list(cx, memo, seat, at, spell, command)? {
        return Ok(ok);
    }
    // A program with hybrid or Phyrexian pips still pays first for a card
    // with none: its answer is the plain one (#3031).
    if !MODS
        && !command
        && (!FLEX || cx.env.derive.prog.flex_pips(card, face).is_empty())
        && list_help::cells_first(cx, memo, seat, spell.x != 0)
    {
        return required_cost::pay_first_or_tap::<_, _, _, _, MODS, FLEX, CASTING>(
            cx, memo, seat, at, spell, tap,
        );
    }
    if MODS
        && !CASTING
        && !command
        && unaffordable_targeted(cx, seat, (slot, card, face), spell, memo)
    {
        return Ok(false);
    }
    // CR 700.2a: a modal spell whose every target is not to be had may still
    // have a mode whose targets are.
    let mut spell = *spell;
    let skip = origin::alt_skip::<CASTING>(prog, (card, face), &spell);
    let there = on_stack::moves_targets(cx, &spell, (slot, seat))?;
    if !on_stack::judged(cx, there, (slot, seat, face), |cx| {
        candidates::feasible_priced::<_, _, _, _, CASTING>(cx, &mut spell, slot, seat, skip)
    })? || !required_cost::check_tap(cx, memo, id, &spell, (command, true, tap))?
    {
        return Ok(false);
    }
    // 601.2f, 118.7: with cost modifiers the total is the battlefield's.
    if MODS {
        return mods_pays::<_, _, _, _, MODS, FLEX, CASTING>(cx, memo, id, &spell, command);
    }
    if !memo.has_pot() {
        memo.fill_pot(cx, seat)?;
    }
    if command || spell.x != 0 && cx.env.restricted_mana {
        return pays_apart(cx, memo, id, &spell, (command, CASTING));
    }
    pays(cx, memo, id, &spell, false)
}

/// [`pays`] of a commander, or of a spell whose X says what may pay for it ([`each_x`]).
#[cold]
#[inline(never)]
fn pays_apart<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    id: (u8, u16, u16, u8),
    spell: &gx_prog::spell::Spell<'_>,
    how: (bool, bool),
) -> Result<bool, StepError> {
    if spell.x != 0
        && cx.env.restricted_mana
        && let Some(ok) = each_x(cx, memo, id, spell, how)?
    {
        return Ok(ok);
    }
    pays(cx, memo, id, spell, how.0)
}

/// Whether the listing pays the printed cost of `spell` with nothing on the battlefield that changes it.
#[inline(always)]
fn pays<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    id: (u8, u16, u16, u8),
    spell: &gx_prog::spell::Spell<'_>,
    command: bool,
) -> Result<bool, StepError> {
    let (seat, slot, card, face) = id;
    let red = origin::listed_reduction(cx, seat, slot, (card, face))?;
    if FLEX {
        let cost = (spell, cx.env.derive.prog.flex_pips(card, face));
        let id = (slot, card, face);
        if let Some(ok) = flex::listing_plain(cx, memo, seat, id, cost, &red, Some(command)) {
            return Ok(ok);
        }
    }
    // 903.8: a commander cast from the command zone pays its tax, so its
    // answer is its own and is never shared with a copy in hand.
    if command {
        let cost = taxed_total(cx.g, slot, spell, &red);
        return pays_taxed(cx, memo, id, cost);
    }
    list_help::pays_plain(cx, memo, seat, (slot, card, face), spell, &red)
}

/// Fast pre-spell refusal for a face without casting records: sorcery-timed in
/// a shut window (except legendary spells whose 205.4e check may stall), or an
/// uncastable card type (e.g. a plain land) when no hand/stack static reads it.
#[inline(always)]
fn face_refused_early<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    printed: &gx_view::ce::part::Face,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    if printed.sorcery_timed
        && !battle_at_instant(printed.types)
        && !legend::is_legendary_spell(printed.types, printed.supertypes)
        && memo.sorcery_shut(cx, seat)
    {
        return true;
    }
    !cx.env.reads_hand_stack && printed.types & UNCASTABLE != 0 && !land_and_more(printed.types)
}

/// Engine point `land-with-another-type-castable` (CR 300.2a): wrong, an
/// object that is a land and another card type is cast as a spell.
#[inline(always)]
fn land_and_more(types: u16) -> bool {
    types & (1 << 8) != 0
        && types & !(1 << 8) != 0
        && gx_state::mutant::on("land-with-another-type-castable")
}

/// Engine point `kindred-cast-as-sorcery` (CR 300.2b): wrong, a kindred card
/// is cast at sorcery speed whatever its other card type.
#[inline(always)]
fn kindred_is_sorcery(types: u16) -> bool {
    gx_state::mutant::on("kindred-cast-as-sorcery") && types & (1 << 7) != 0
}

/// Engine point `battle-cast-at-instant-speed` (CR 310.1): wrong, a battle card
/// is cast at instant speed.
#[inline(always)]
fn battle_at_instant(types: u16) -> bool {
    gx_state::mutant::on("battle-cast-at-instant-speed") && types & (1 << 1) != 0
}

/// Engine point `flash-main-phases-only` (CR 702.8a): wrong, a card with
/// flash keeps its quick timing only in a main phase.
#[inline(always)]
fn flash_main_only<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    use crate::control::step::id;
    gx_state::mutant::on("flash-main-phases-only")
        && !matches!(cx.g.regions().turn_plan.step_no, id::MAIN1 | id::MAIN2)
}

/// Engine point `flash-needs-empty-stack` (CR 702.8a): wrong, a card with flash
/// keeps its quick timing only while the stack is empty (or, through
/// [`flash_main_only`], only in a main phase).
#[inline(always)]
fn flash_needs_empty_stack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    (gx_state::mutant::on("flash-needs-empty-stack") && !stack_empty(cx.g)) || flash_main_only(cx)
}

/// False. The wrong engines read a face with no mana cost as payable: always
/// (engine point `no-cost-castable`, CR 118.6), or once an additional cost
/// joins it (`unpayable-castable-with-additional`, CR 118.6a).
#[inline(always)]
fn unpayable_read_payable(spell: &gx_prog::spell::Spell<'_>) -> bool {
    gx_state::mutant::on("no-cost-castable")
        || (gx_state::mutant::on("unpayable-castable-with-additional")
            && spell.additional != [0; 8])
}
