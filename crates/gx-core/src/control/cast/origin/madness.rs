//! `gx-core::control::cast::origin::madness`: the cast a madness trigger makes
//! (CR 702.35a, 702.35b): its owner casts the exiled card by paying its
//! madness cost rather than its mana cost, an alternative cost (CR 118.9).
//!
//! [`payable`] is the test `cast::begin_resolving_madness` makes before it
//! pushes the `Cast` frame (05 "no dead end"): the printed cast's tests
//! ([`super::printed_testable`]) with the madness cost in place of the mana
//! cost and no timing test, since the card is cast while the trigger resolves
//! (CR 608.2g): legendary instants and sorceries (CR 205.4e), a legal candidate
//! for every target (CR 601.2c) and a total payable under the battlefield's
//! cost modifiers (CR 601.2f, 601.2g). [`cost`] is the cost stage `TOTAL` locks
//! for a spell whose cast-as mode is [`super::MADNESS`] (`origin::base`).
//!
//! Cost: cold; reached only by a madness trigger's cast.

use gx_prog::spell::{Pips, Spell, Timing};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::UNCASTABLE;
use crate::control::{Ctx, GameStore, StepError};

/// `facts::ALT` ordinal (0-based; written as 31) for madness casts (CR 702.35b, 118.9).
pub(super) const ALT_ORD: u32 = 30;

/// The madness cost stage `TOTAL` locks for face `face` of card `card`
/// (CR 702.35b, 118.9); `None` (unpayable) when the face has none.
pub(super) fn cost(
    prog: &dyn gx_view::derive::Program,
    card: u16,
    face: u8,
    spell: &Spell<'_>,
) -> Option<Pips> {
    // The wrong engine (scoped point `MadnessPaysManaCost`) locks the mana cost.
    if gx_state::mutant::on("madness-pays-mana-cost") {
        return Some(spell.cost);
    }
    prog.madness_cost(card, face)
}

/// Applies the face's madness `{X}` count to `spell` (CR 702.35b, 107.3a, 107.3b).
#[cold]
#[inline(never)]
pub(in crate::control::cast) fn apply_x(
    prog: &dyn gx_view::derive::Program,
    card: u16,
    face: u8,
    spell: &mut Spell<'_>,
) {
    if !gx_state::mutant::on("madness-x-unannounced") {
        spell.x = prog.madness_x(card, face);
    }
}

/// The spell at `stage::PROPOSE`, with `madness_x` when cast via madness.
pub(in crate::control::cast) fn spell_at<'p, G: EmitStore>(
    g: &mut G,
    prog: &'p dyn gx_view::derive::Program,
    slot: u16,
    face_word: u32,
) -> Option<Spell<'p>> {
    let face = face_word as u8;
    let mut sp = crate::control::cast::faces::spell_at(g, prog, slot, face)?;
    if (face_word >> 8) as u8 == super::MADNESS
        && let Some(card) = g.regions().slots.get(usize::from(slot)).map(|s| s.card)
    {
        apply_x(prog, card, face, &mut sp);
    }
    Some(sp)
}

/// The spell of stack slot `slot`, with `madness_x` when cast via madness.
pub(in crate::control::cast) fn spell_of<'p, G: EmitStore>(
    g: &mut G,
    prog: &'p dyn gx_view::derive::Program,
    slot: u16,
) -> Option<Spell<'p>> {
    // Three fields, not the whole slot: a copied `Slot` outlives the `spell` call.
    let (card, face, cast_as) = {
        let s = g.regions().slots.get(usize::from(slot))?;
        if s.stack_source != 0 {
            return crate::control::cast::ability_effect(prog, s);
        }
        (s.card, s.face, s.cast_as)
    };
    let mut sp = crate::control::cast::facedown::cast_spell(prog, (card, face), cast_as)?;
    if cast_as == super::MADNESS {
        apply_x(prog, card, face, &mut sp);
    }
    Some(sp)
}

/// Whether stack object `o` was cast for its madness cost (CR 702.35b, 118.9).
pub(in crate::control::cast) fn cast_with<G: EmitStore>(g: &mut G, o: ObjRef) -> bool {
    !gx_state::mutant::on("madness-branch-unpaid")
        && g.regions()
            .slots
            .get(usize::from(o.slot))
            .is_some_and(|s| s.cast_as == super::MADNESS)
}

/// Whether `seat` can cast face `face` of the card in `slot` for its madness
/// cost now (CR 702.35a, 608.2g): see the module doc.
pub(in crate::control::cast) fn payable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    face: u8,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some((card, from)) = ({
        let r = cx.g.regions();
        r.slots.get(usize::from(slot)).map(|s| {
            (
                s.card,
                crate::target::code_of(s.zone, r.n).unwrap_or(crate::exec::zone_code::EXILE),
            )
        })
    }) else {
        return Ok(false);
    };
    let (Some(c), Some(mut spell)) = (prog.madness_cost(card, face), prog.spell(card, face)) else {
        return Ok(false);
    };
    // CR 305.9: a land card is never cast.
    if prog.face(card, face).types & UNCASTABLE != 0 {
        return Ok(false);
    }
    spell.cost = cost(prog, card, face, &spell).unwrap_or(c);
    apply_x(prog, card, face, &mut spell);
    spell.timing = Timing::Instant;
    // CR 101.2, 601.3: "can't" beats the permission.
    let asked = (card, face, super::MADNESS, from);
    super::super::ban::casting(cx, seat, asked, spell.x != 0, |cx| {
        super::testable(cx, seat, (slot, card), &spell, false, face)
    })
}
