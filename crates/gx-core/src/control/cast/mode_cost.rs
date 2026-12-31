//! `gx-core::control::cast::mode_cost`: the listing of a modal spell whose
//! modes each have a cost of their own (CR 601.3, 700.2h, 702.172a, 601.2f).
//!
//! The mode stage refuses a mode the seat cannot pay for, but only once the
//! cast began, so a spell with no payable mode would be a dead end. The
//! listing tests the printed cost with each feasible mode's cost added and
//! lists the spell when one passes. A pick that may choose no mode (a
//! budget, `ModePick::least` 0) takes the plain path. Cost: the test is in the
//! listing's copy for programs with casting records only (`Env::has_casting`
//! counts own-cost modes), on a face [`face`] names or one with records;
//! every other face keeps the lean path and reads one bool.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md) "Modes and their targets".

use gx_prog::spell::{Pips, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Program;

use super::super::{Ctx, GameStore, StepError};
use super::{Listing, MAX_MODES, costmods, list_help, modes, on_stack, origin};

/// Whether one of `spell`'s own-cost modes must be paid.
pub(super) fn own(prog: &dyn Program, spell: &Spell<'_>) -> bool {
    !prog.mode_costs(spell.routine).is_empty() && prog.mode_pick(spell.routine).least() >= 1
}

/// Whether one of the own-cost modes of face `face` of `card` must be paid: such a
/// face takes the listing's full path, as one with casting records does.
#[cold]
#[inline(never)]
pub(super) fn face(prog: &dyn Program, card: u16, face: u8) -> bool {
    prog.spell(card, face).is_some_and(|s| own(prog, &s))
}

/// The listing of a spell that [`own`]s costs, else `None`: the printed cost plus each feasible mode's cost (CR
/// 700.2h), until one can be paid; the answer is the listing's for this card
/// and face; a commander's tax (CR 903.8) and flex pips are priced as the plain listing does.
#[cold]
#[inline(never)]
pub(super) fn list<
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
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    command: bool,
) -> Result<Option<bool>, StepError> {
    let prog = cx.env.derive.prog;
    if !cx.env.has_mode_costs || !own(prog, spell) {
        return Ok(None);
    }
    let costs = prog.mode_costs(spell.routine);
    // Wrong engine (scoped point `SpreeListedUnpayable`): no mode is priced.
    let free = gx_state::mutant::on("spree-listed-unpayable");
    let there = on_stack::moves_targets(cx, spell, (slot, seat))?;
    let at = (slot, seat, face);
    let mut any = false;
    for m in 0..u32::from(spell.modes).min(MAX_MODES) {
        let test = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
            modes::feasible_mode(cx, prog, spell, slot, seat, m, None)
        };
        if !free && !on_stack::judged(cx, there, at, test)? {
            continue;
        }
        let mut with = *spell;
        let own = costs.get(m as usize).filter(|_| !free).unwrap_or(&[0; 8]);
        for (a, c) in with.additional.iter_mut().zip(own) {
            *a = a.saturating_add(*c);
        }
        if MODS {
            let opt = costmods::PayOpt {
                command,
                mode: Some(m),
                ..costmods::PayOpt::PRINTED
            };
            any = costmods::pays(cx, memo, seat, (slot, card, face), &with, opt)?;
            // CR 601.2c, 601.2f, 601.2h: a target of this mode may add a cost that cannot be paid.
            let way = costmods::taxed::Way {
                command,
                mode: Some(m),
                ..costmods::taxed::Way::PRINTED
            };
            let who = (seat, slot, card, face);
            any = any && !costmods::taxed::listing_refuses(cx, memo, who, &with, way)?;
        } else {
            if !memo.has_pot() {
                memo.fill_pot(cx, seat)?;
            }
            let red = origin::listed_reduction(cx, seat, slot, (card, face))?;
            any = plain(cx, memo, seat, (slot, card, face), (&with, &red), command)?;
        }
        // CR 118.8: the part that a permission has beside the cost is in one question with the mode's.
        let id = (seat, slot, card, face);
        if any
            && cx.env.cost_for.is_some()
            && let Some(paid) =
                origin::top_permit::cost::beside_paid(cx, memo, id, (&with, 0, true))?
        {
            any = paid;
        }
        if any {
            break;
        }
    }
    if !command {
        memo.note_paid(card, face, any);
    }
    Ok(Some(any))
}

/// The plain test of one mode's total (no cost modifiers): flex pips take the
/// flex listing (the mode's cost is in `with.additional`), a cast from the command
/// zone adds the tax (CR 903.8), else the lean test.
fn plain<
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
    (slot, card, face): (u16, u16, u8),
    (with, red): (&Spell<'_>, &Pips),
    command: bool,
) -> Result<bool, StepError> {
    let any = origin::top_permit::listed(cx, memo, seat, (slot, card, face))?;
    let symbols = memo.symbols(cx.env.derive.prog, (card, face), true);
    if let Some(ok) = super::flex::listing_pays(
        cx,
        seat,
        (slot, card, face),
        (with, symbols),
        memo.supply(),
        (&[0; 8], red, &[0; 8], any),
        command,
    ) {
        return Ok(ok);
    }
    if command {
        let admit =
            super::super::admit::spell_to_be(cx, seat, (slot, card, face), None) | any.admit();
        // Wrong engine (scoped point `ModeListingNoTax`): the tax is left out.
        let tax = if gx_state::mutant::on("mode-listing-no-tax") {
            0
        } else {
            super::super::commander::tax(cx.g, slot)
        };
        let t = super::total::with_generic(super::locked_total(with, red), tax);
        return super::convoke::pays(cx, seat, (card, face), memo.supply(), &t, admit);
    }
    list_help::pays_plain(cx, memo, seat, (slot, card, face), with, red)
}

/// The answer for a cast from another zone under a permission (`origin`),
/// `None` when the plain path decides: a spell that must pay for one of its
/// modes is a cast only while some feasible mode can be paid on top of the
/// cost, as a cast from the hand is (CR 700.2h, 601.2f). The memo's answer for
/// the card in the hand is kept.
#[cold]
#[inline(never)]
pub(super) fn origin<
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
    (spell, priced): (&Spell<'_>, &Option<Spell<'_>>),
    printed_cost: bool,
) -> Result<Option<bool>, StepError> {
    if !printed_cost
        || !cx.env.has_casting
        || spell.modes == 0
        || gx_state::mutant::on("origin-mode-cost-unchecked")
    {
        return Ok(None);
    }
    let saved = memo.save_paid();
    let ok = list(
        cx,
        memo,
        seat,
        (slot, card, face),
        priced.as_ref().unwrap_or(spell),
        false,
    );
    memo.restore_paid(saved);
    ok
}
