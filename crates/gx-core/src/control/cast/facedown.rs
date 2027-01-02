//! `gx-core::control::cast::facedown`: the cast of a card face down (CR 708.4,
//! 702.37b, 702.168a): the spell is a 2/2 creature spell with no name, cost or
//! abilities, put on the stack face down for {3}.
//!
//! [`castable`] is the listing's test for the action `faces::list_card`
//! appends after the printed cast of a card whose program says
//! `has_face_down_cast`: a creature spell with no target at sorcery speed or under a flash permission (a
//! face-down spell has no ability to give it flash), whose price [`COST`] the
//! pool and what could be made can pay, under the battlefield's cost
//! modifiers (CR 601.2f) as a flashback's is. The stack object's `cast_as`
//! byte is `FACE_DOWN`: `PushSpell`'s fold sets its face-down status, and
//! `origin::base` prices it at [`COST`] when stage `TOTAL` locks the cost.
//!
//! Cost: nothing for a card without the fact; with it, one pass of the
//! printed cast's tests, out of line of the printed listing.
//!
//! Design: [11-copy-faces.md](../../../../../docs/hld/11-copy-faces.md).

use core::mem::offset_of;

use gx_prog::spell::{GENERIC, Pips, Spell, Timing};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d13_multiplayer::SeatHeader;

use super::{Listing, costmods, header_byte, locked_total, main_phase, stack_empty};
use crate::control::{Ctx, GameStore};

/// The price of a face-down cast: generic {3} (CR 708.4, 702.37b).
pub(super) const COST: Pips = {
    let mut p = [0; 8];
    p[GENERIC] = 3;
    p
};

/// The spell of `face` of `card`; for a land card with a face-down cast, which
/// has no spell row, a creature spell with no effect of its own (CR 708.4,
/// 702.168a): the face-down cast prices it at [`COST`] and puts it on the stack.
pub(super) fn spell_of(
    prog: &dyn gx_view::derive::Program,
    card: u16,
    face: u8,
) -> Option<Spell<'_>> {
    prog.spell(card, face).or_else(|| {
        (face == 0
            && prog.face(card, 0).types & super::UNCASTABLE != 0
            && prog.has_face_down_cast(card))
        .then_some(Spell {
            timing: Timing::Sorcery,
            ..Spell::EMPTY
        })
    })
}

/// [`spell_of`] for a spell on the stack that was cast as `cast_as`: a face-down one has no mana cost, so no X
/// is announced for it (CR 107.3a, 708.4).
pub(super) fn cast_spell(
    prog: &dyn gx_view::derive::Program,
    (card, face): (u16, u8),
    cast_as: u8,
) -> Option<Spell<'_>> {
    // Written in place, so the spell is not copied once more for the test.
    let mut spell = spell_of(prog, card, face);
    if let Some(s) = &mut spell
        && s.x != 0
        && cast_as == gx_state::event::emit::cast_as::FACE_DOWN
        // Engine point (CR 107.3a, 708.4; wrong): the X of the hidden card is asked and paid for.
        && !gx_state::mutant::on("face-down-cast-asks-for-x")
    {
        s.x = 0;
    }
    spell
}

/// Whether `seat` may cast the card in `slot` face down now: the card's
/// face-down characteristics (a creature with no other types) are castable,
/// it is sorcery speed, and {3} under the battlefield's cost modifiers is
/// payable. The memo's answer for
/// the printed cast is left as it was.
#[cold]
#[inline(never)]
pub(super) fn castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    let prog = cx.env.derive.prog;
    let Some(mut spell) = spell_of(prog, card, 0) else {
        return false;
    };
    // CR 708.4, 702.168a: the face-down spell is a creature spell with no other
    // types, so only the face-down characteristics gate the cast; the printed
    // face's land or other uncastable type does not refuse it.
    if gx_state::mutant::on("face-down-cast-refuses-land")
        && prog.face(card, 0).types & super::UNCASTABLE != 0
    {
        return false;
    }
    // CR 601.3e, 702.168a: sorcery timing, or a permission to cast spells as
    // though they had flash, asked about the face-down spell (CR 708.4).
    let profile = prog.face_down_profile(card);
    let open = header_byte(cx.g, offset_of!(SeatHeader, active)) == seat
        && stack_empty(cx.g)
        && main_phase(cx.g);
    let asked = super::flash::Asked {
        slot,
        card,
        face: 0,
        down: Some(profile),
    };
    if !open
        && (gx_state::mutant::on("face-down-cast-ignores-flash-permission")
            || !memo.sorcery_ok(cx, seat, asked).unwrap_or(false))
    {
        return false;
    }
    // Engine point (CR 702.37c): the face-down cast costs the printed mana
    // cost, not {3}.
    if !gx_state::mutant::on("face-down-cast-costs-printed")
        // Engine point (CR 702.168a): a disguise cast pays the printed cost too.
        && !(profile == gx_view::ce::part::face_down::DISGUISE
            && gx_state::mutant::on("disguise-cast-costs-printed"))
    {
        spell.cost = COST;
    }
    spell.additional = [0; 8];
    let saved = memo.save_paid();
    let Ok(asked) = memo.ask_for(cx, seat, slot, 0) else {
        return false;
    };
    let ok = if MODS {
        costmods::pays(
            cx,
            memo,
            seat,
            (slot, card, 0),
            &spell,
            costmods::PayOpt {
                face_down: Some(profile),
                printed_cost: false,
                ..costmods::PayOpt::PRINTED
            },
        )
        .unwrap_or(false)
    } else {
        if !memo.has_pot() && memo.fill_pot(cx, seat).is_err() {
            memo.asked_for(cx, asked);
            memo.restore_paid(saved);
            return false;
        }
        let admit = super::super::admit::spell_to_be(cx, seat, (slot, card, 0), Some(profile));
        let red: Pips = [0; 8];
        memo.pays(&locked_total(&spell, &red), admit)
    };
    memo.asked_for(cx, asked);
    memo.restore_paid(saved);
    ok
}
