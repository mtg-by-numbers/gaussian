//! `gx-core::control::cast::origin::alt_cast`: a spell its caster can pay
//! only by its alternative cost (CR 601.2b, 118.9), and an alternative cost
//! under a battlefield-count condition (CR 118.9, 601.2f).
//!
//! **The listing** ([`listed`]): the printed cast's test
//! (`cast::castable_card`), and when it fails on a face with a
//! [`gx_prog::casting::flag::ALTERNATIVE`] record, the same test with the
//! record's cost in place of the mana cost ([`super::printed_testable`]):
//! timing, targets and the total under the battlefield's cost modifiers, the
//! spell's additional costs kept (CR 118.9d), the record's condition holding
//! ([`affinity::holds`]), and its tap leg payable. A tap leg is payable when
//! `n` of its candidates each leave the total payable once tapped (a permanent
//! tapped as a cost makes no mana, CR 601.2g, 601.2h), the guard stage
//! `COSTS` applies to each pick (`cast::costs`).
//!
//! **The question** ([`announce`]): the alternative-cost question is posed
//! only while the printed cost can be paid; when it cannot, the cast takes
//! the alternative with no question (05 "no dead end": a listed cast is never
//! led to a cost it cannot pay). **The condition** ([`offered`]): an
//! alternative cost whose record has [`gx_prog::casting::flag::AT_LEAST`] is
//! offered only while its count holds ("if there are thirteen or more
//! creatures on the battlefield").
//!
//! Cost: a program with no casting record pays one flag test per card the
//! printed listing refuses; a face with no alternative record one record
//! scan. The tap-leg guard computes the potential once per candidate, only
//! for a card whose mana cost cannot be paid.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::{Leg, Spell, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{
    FLAGS, Listing, SEAT, SlotWalk, UNCASTABLE, affinity, ask, castable_card, costmods, costs,
    flag, kick, required_cost, total, turn_bound,
};
use super::{alt_record, face_of, printed_testable};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, commander};

/// Whether `seat` may cast face `face` of the card in `slot` now, at its mana
/// cost or, failing that, at its alternative cost (CR 601.2b, 118.9). `at` is
/// the card id and whether the seat may cast it from where it lies.
#[inline(always)]
pub(in crate::control::cast) fn listed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    at: (u16, bool),
    face: u8,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    if castable_card(cx, seat, slot, at, face, memo)? {
        return Ok(true);
    }
    // The wrong engine (scoped point `AltCostNotListed`) lists the printed cost only.
    if !cx.env.has_casting || gx_state::mutant::on("alt-cost-not-listed") {
        return Ok(false);
    }
    alt_castable(cx, seat, slot, at, face, memo)
}

/// [`listed`]'s alternative-cost test, out of line: the face's
/// `ALTERNATIVE` record, its condition, and the printed cast's other tests
/// with the record's cost (plus a commander's tax, CR 903.8) as the mana cost.
#[inline(never)]
fn alt_castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, in_hand): (u16, bool),
    face: u8,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(rec) = alt_record(prog, card, face).map(|(_, r)| *r) else {
        return Ok(false);
    };
    let command = !in_hand && commander::from_command(cx.g, seat, slot);
    let Some(mut spell) = prog.spell(card, face).filter(|_| in_hand || command) else {
        return Ok(false);
    };
    // CR 305.9, 601.3: an uncastable type or a turn bound refuses it
    // whatever cost is paid.
    if prog.face(card, face).types & UNCASTABLE != 0
        || !turn_bound::allows(cx, seat, card, face)?
        || !affinity::holds(cx, seat, slot, &rec)?
    {
        return Ok(false);
    }
    let tax = if command {
        commander::tax(cx.g, slot)
    } else {
        0
    };
    spell.cost = total::with_generic(rec.cost(spell.cost), tax);
    // CR 118.3, 118.8, 118.9d: the required additional costs stay on top of
    // the alternative, as the printed listing prices them (a cost choice's
    // mana when its sacrifice cannot be paid).
    let mut own = None;
    if !required_cost::listed(cx, (seat, slot, face), &spell, &mut own)? {
        return Ok(false);
    }
    let spell = own.unwrap_or(spell);
    if !printed_testable(cx, seat, (slot, card), &spell, memo, false, face)? {
        return Ok(false);
    }
    if rec.alt.kind == 0 {
        return Ok(true);
    }
    leg_payable::<_, _, _, _, MODS, FLEX>(cx, seat, (slot, card, face), &spell, &rec.alt)
}

/// Whether the alternative cost's leg `l` can be paid beside `spell`'s
/// total (CR 601.2b, 601.2h, 118.3): `n` candidates, and for a tap leg `n`
/// that each leave the total payable once tapped.
fn leg_payable<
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
    spell: &Spell<'_>,
    l: &Leg,
) -> Result<bool, StepError> {
    let incarnation =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.incarnation);
    let o = ObjRef { slot, incarnation };
    let mut walk = SlotWalk::empty();
    costs::each(cx, o, seat, l, |c| {
        walk.insert(c.slot);
        true
    })?;
    let mut have = 0u16;
    while have < l.n
        && let Some(c) = walk.pop()
    {
        // The wrong engine (scoped point `AltListingTapIgnoresMana`) counts a
        // tap that leaves the total unpayable.
        let keeps = l.kind != leg::TAP_UNTAPPED
            || gx_state::mutant::on("alt-listing-tap-ignores-mana")
            || keeps_mana::<_, _, _, _, MODS, FLEX>(cx, seat, (slot, card, face), spell, c)?;
        have += u16::from(keeps);
    }
    Ok(have >= l.n)
}

/// Whether `spell`'s total stays payable from `seat`'s potential without the
/// permanent in `tapped` (CR 601.2g, 601.2h), under the same tests as the
/// listing ([`printed_testable`]) over a listing memo of its own.
fn keeps_mana<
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
    spell: &Spell<'_>,
    tapped: u16,
) -> Result<bool, StepError> {
    let mut m = Listing::<MODS, FLEX>::new();
    let s = m
        .full
        .insert(crate::mana::Supply::of([0; gx_state::event::mana::CELLS]));
    crate::control::activate::try_potential_into_without(
        cx,
        seat,
        ([Some(tapped), None], None),
        s,
    )?;
    if MODS {
        let a = m.active.insert(costmods::Active::NONE);
        costmods::Active::collect(cx, seat, a)?;
    }
    printed_testable(cx, seat, (slot, card), spell, &mut m, false, face)
}

/// Whether the face of stack object `o` has an alternative-cost record whose
/// condition holds for the cast in frame `f` (CR 118.9, 601.2b).
pub(super) fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> bool {
    let prog = cx.env.derive.prog;
    let Some(rec) = face_of(cx.g, o).and_then(|(card, face)| alt_record(prog, card, face)) else {
        return false;
    };
    let rec = *rec.1;
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    affinity::holds(cx, seat, o.slot, &rec).unwrap_or(false)
}

/// The announce stage's alternative-cost question for spell `o` (CR 601.2b,
/// 118.9): asked while the printed cost can be paid; otherwise the cast takes
/// the alternative with no question, and `None` goes on with the stage.
pub(super) fn announce<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
    spell: &Spell<'_>,
) -> Result<Option<Flow>, StepError> {
    // The wrong engine (scoped point `AltPrintedOfferedUnpayable`) asks
    // whatever the printed cost's payability.
    if gx_state::mutant::on("alt-printed-offered-unpayable")
        || kick::Pay::build(cx, f, seat, spell, o)?.is_some_and(|p| p.pays_extra([0; 8]))
    {
        return Ok(Some(ask(seat)));
    }
    let at = f.at as usize + FLAGS;
    let fl = cx.read(at, 1) as u8 | flag::ALT_ASKED | flag::ALT;
    cx.set(at, 1, u64::from(fl))?;
    Ok(None)
}
