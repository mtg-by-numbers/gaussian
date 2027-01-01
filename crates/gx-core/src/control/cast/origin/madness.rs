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
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::UNCASTABLE;
use crate::control::{Ctx, GameStore, StepError};
use crate::trigger::miracle;

/// The madness cost stage `TOTAL` locks for face `face` of card `card`
/// (CR 702.35b, 118.9), or that of the miracle the card in `slot` was given (CR 702.94a); `None`
/// (unpayable) when the face has none.
pub(super) fn cost<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
) -> Option<Pips> {
    // The wrong engine (scoped point `MadnessPaysManaCost`) locks the mana cost.
    if gx_state::mutant::on("madness-pays-mana-cost") {
        return Some(spell.cost);
    }
    given(g, prog, slot, spell.cost).or_else(|| prog.madness_cost(card, face))
}

/// The cost of the miracle that the card in `slot` was given and is cast for (CR 702.94a), in place of its mana
/// cost `printed`.
pub(super) fn given<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
    printed: Pips,
) -> Option<Pips> {
    let c = miracle::given_cost(g, prog, slot)?;
    // Engine point (CR 118.9): wrong, the mana cost is paid.
    let wrong = gx_state::mutant::on("given-miracle-pays-the-mana-cost");
    Some(if wrong { printed } else { c })
}

/// Applies the face's madness `{X}` count to `spell` (CR 702.35b, 107.3a, 107.3b). A given miracle has none.
#[cold]
#[inline(never)]
pub(in crate::control::cast) fn apply_x<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    (slot, card, face): (u16, u16, u8),
    spell: &mut Spell<'_>,
) {
    if miracle::given_cost(g, prog, slot).is_some() {
        spell.x = 0;
    } else if !gx_state::mutant::on("madness-x-unannounced") {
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
        apply_x(g, prog, (slot, card, face), &mut sp);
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
        apply_x(g, prog, (slot, card, face), &mut sp);
    }
    Some(sp)
}

/// Whether stack object `o` was cast for its madness cost (CR 702.35b, 118.9).
pub(in crate::control::cast) fn cast_with<G: EmitStore>(g: &mut G, o: ObjRef) -> bool {
    g.regions()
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
    (face, mode): (u8, u8),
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
    if let Some((_, at)) = cx.env.cost_for.filter(|c| c.0 == slot) {
        let id = (seat, slot, card, face);
        let asked = (slot, card, face, mode, from);
        return super::super::ban::casting(cx, seat, asked, false, |cx| {
            super::alt_cast::resolving(cx, id, at)
        });
    }
    // Only a given miracle is for more than the face the card shows (CR 702.94a, 709.3a, 715.3a).
    if mode != cast_as::NORMAL && miracle::given_cost(cx.g, prog, slot).is_none() {
        return Ok(false);
    }
    let Some(mut spell) = prog.spell(card, face) else {
        return Ok(false);
    };
    let Some(c) = cost(cx.g, prog, (slot, card, face), &spell) else {
        return Ok(false);
    };
    // CR 305.9: a land card is never cast.
    if prog.face(card, face).types & UNCASTABLE != 0 {
        return Ok(false);
    }
    spell.cost = c;
    apply_x(cx.g, prog, (slot, card, face), &mut spell);
    spell.timing = Timing::Instant;
    // CR 101.2, 601.3: "can't" beats the permission.
    let mode = if mode == cast_as::NORMAL {
        super::MADNESS
    } else {
        mode
    };
    let asked = (slot, card, face, mode, from);
    super::super::ban::casting(cx, seat, asked, spell.x != 0, |cx| {
        super::testable(cx, seat, (slot, card), &spell, false, face)
    })
}
