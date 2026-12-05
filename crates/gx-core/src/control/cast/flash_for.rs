//! `gx-core::control::cast::flash_for`: a card's own permission to be cast as though it had flash for
//! a surcharge (CR 601.3c, 702.8a: "You may cast this spell as though it had
//! flash if you pay {2} more to cast it"), a `FLASH_FOR` casting record.
//!
//! The listing offers such a card outside the window when its total with the
//! surcharge is payable ([`listed`]). The cast's frame remembers that it
//! needed the permission ([`super::flag::FLASH_FOR`], set as the cast begins, while
//! the card is still where it was cast from: by stage `TOTAL` it is on the
//! stack, so the window can no longer be read). Stage `TOTAL` and
//! `announce::x_max` add the surcharge only then ([`add`]): a cast inside
//! the window, or one another permission allows ([`super::flash::ok`]),
//! pays the printed cost.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use core::mem::offset_of;

use gx_prog::spell::{Pips, Spell, Timing};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_view::derive::Program;

use super::flag::FLASH_FOR;
use super::{header_byte, main_phase, stack_empty};
use crate::control::{Ctx, GameStore, StepError};

/// The surcharge of face `face` of `card`'s flash-for record, if it has one.
fn surcharge(prog: &dyn Program, (card, face): (u16, u8)) -> Option<Pips> {
    if !prog.has_casting() {
        return None;
    }
    prog.casting(card, face)
        .iter()
        .find(|c| c.flash_for())
        .map(|c| c.pips)
}

/// `p` added to `t`, pip by pip.
fn plus(t: &mut Pips, p: &Pips) {
    for (a, b) in t.iter_mut().zip(p) {
        *a = a.saturating_add(*b);
    }
}

/// The listing outside the sorcery-timing window (CR 601.3c): `true` when
/// face `face` of `card` has a flash-for record, with `own` taking `spell`
/// with the surcharge added to its additional cost, so the pay test reads
/// the total the cast will lock.
pub(super) fn listed<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    card_face: (u16, u8),
    spell: &Spell<'p>,
    own: &mut Option<Spell<'p>>,
) -> bool {
    if !cx.env.has_casting {
        return false;
    }
    let Some(p) = surcharge(cx.env.derive.prog, card_face) else {
        return false;
    };
    let mut s = *spell;
    plus(&mut s.additional, &p);
    *own = Some(s);
    true
}

/// The frame flag a cast by `seat` of the card in `slot` as `face` starts
/// with: [`FLASH_FOR`] when it is a sorcery-timed spell without flash, the
/// window is shut, no other permission allows it ([`super::flash::ok`]) and
/// its face has a flash-for record (CR 601.3c, 702.8a); else 0. Read before
/// the card moves (CR 601.2a).
pub(super) fn begin_flag<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> Result<u8, StepError> {
    if !cx.env.has_casting {
        return Ok(0);
    }
    let Some(card) = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card) else {
        return Ok(0);
    };
    let prog = cx.env.derive.prog;
    let sorcery = prog
        .spell(card, face)
        .is_some_and(|s| s.timing == Timing::Sorcery);
    if !sorcery
        || prog.face(card, face).keywords & gx_view::chars::kw::FLASH != 0
        || surcharge(prog, (card, face)).is_none()
    {
        return Ok(0);
    }
    let open = header_byte(cx.g, offset_of!(SeatHeader, active)) == seat
        && stack_empty(cx.g)
        && main_phase(cx.g);
    if open || super::flash::ok(cx, seat, (card, face))? {
        return Ok(0);
    }
    Ok(FLASH_FOR)
}

/// Adds the surcharge to the mana cost `base` of stack object `slot` when its
/// frame's flags `fl` say the cast used the permission (CR 601.2f: an
/// additional cost joins the total; 601.3c).
pub(super) fn add<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16, fl: u8, base: &mut Pips) {
    if fl & FLASH_FOR == 0 || gx_state::mutant::on("flash-for-surcharge-unpaid") {
        return;
    }
    let Some(cf) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))
    else {
        return;
    };
    if let Some(p) = surcharge(prog, cf) {
        plus(base, &p);
    }
}
