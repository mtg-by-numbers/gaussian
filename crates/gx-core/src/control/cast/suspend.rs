//! `gx-core::control::cast::suspend`: the casting half of suspend (CR
//! 702.62a, 702.62c, 702.62d).
//!
//! - [`could_begin`]: "If you could begin to cast this card by putting it onto
//!   the stack from your hand" (CR 702.62a), the test suspend's special action
//!   makes (`control::special::suspend`): the card is in the seat's hand and a
//!   spell, the seat could cast it now by its timing (a main phase of its own
//!   turn with an empty stack, unless it is an instant or has flash, CR 307.1,
//!   117.1a; a flash permission, CR 601.3), and nothing prohibits the cast:
//!   split second (CR 702.61a, 702.62c) or a legendary instant or sorcery
//!   without a legend (CR 205.4e). Whether its costs could be paid is not
//!   asked: the cast only begins (a card with no mana cost may be suspended).
//! - [`begin_resolving`]: the last-counter trigger's cast (CR 702.62a), during
//!   a resolution (CR 608.2g: no timing test) and without paying its mana cost,
//!   an alternative cost (CR 118.9, 702.62d). The stack object's cast-as mode
//!   is [`SUSPEND`], which `control::resolve` reads as a creature spell enters
//!   to give it haste ([`entering`]).
//!
//! Cost: cold; reached only by a program with a suspend card.

use gx_prog::spell::{Pips, Timing};
use gx_state::event::emit::dur;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};

use super::{UNCASTABLE, begin, flag, main_phase, stack_empty};
use crate::control::{Ctx, GameStore, StepError};

/// The cast-as mode of a spell its suspend trigger cast (CR 702.62a): past the
/// operand's nibble and `origin`'s modes, so only [`begin_resolving`] writes
/// it; the spell goes where it would when it leaves the stack.
pub const SUSPEND: u8 = 17;

/// The cost of suspending the card in `slot` for `seat` now, when `seat` could
/// begin to cast it from its hand (see the module doc); `None` otherwise.
pub(in crate::control) fn could_begin<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<Option<Pips>, StepError> {
    let prog = cx.env.derive.prog;
    let Some(card) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .filter(|s| s.zone == zone::hand(usize::from(seat)))
            .map(|s| s.card)
    else {
        return Ok(None);
    };
    let (Some((_, cost)), Some(spell)) = (prog.suspend(card), prog.spell(card, 0)) else {
        return Ok(None);
    };
    let printed = prog.face(card, 0);
    // CR 702.61a, 702.62c: split second forbids the cast, so the suspend too.
    // The wrong engine (scoped point `SuspendIgnoresSplitSecond`) skips it.
    if printed.types & UNCASTABLE != 0
        || (crate::control::priority::split_second(cx)
            && !gx_state::mutant::on("suspend-ignores-split-second"))
    {
        return Ok(None);
    }
    // CR 205.4e, 702.62c. The wrong engine (`SuspendIgnoresLegendRule`) skips it.
    if !super::legend::legendary_allowed(cx, seat, printed.types, printed.supertypes)?
        && !gx_state::mutant::on("suspend-ignores-legend-rule")
    {
        return Ok(None);
    }
    // CR 601.3: a player who can't cast the card can't begin to.
    if !super::ban::could_begin(cx, seat, (slot, card))? {
        return Ok(None);
    }
    let sorcery = spell.timing == Timing::Sorcery
        && printed.keywords & gx_view::chars::kw::FLASH == 0
        && !gx_state::mutant::on("suspend-any-time");
    if sorcery {
        let active = super::header_byte(
            cx.g,
            core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, active),
        );
        let open = active == seat && stack_empty(cx.g) && main_phase(cx.g);
        if !open && !super::flash::ok(cx, seat, (slot, card, 0))? {
            return Ok(None);
        }
    }
    Ok(Some(cost))
}

/// Casts `card` as `face` while its suspend trigger resolves, without paying
/// its mana cost (CR 702.62a, 702.62d, 118.9; 608.2g: no timing test). A card
/// whose targets cannot be chosen, or a legendary instant or sorcery without a
/// legend, is not cast (CR 601.2c, 205.4e): it remains exiled.
pub fn begin_resolving<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (card, free): (ObjRef, bool),
    (face, mode): (u8, u8),
) -> Result<(), StepError> {
    use crate::exec::cast_flag;
    let flags = cast_flag::SUSPEND | if free { cast_flag::FREE } else { 0 };
    if !super::face_payable(cx, seat, card, flags, (face, mode))? {
        return Ok(());
    }
    let mut r = begin::prepare(cx, seat, super::faces::arg(card.slot, face, mode))?;
    r.flags = if free { flag::FREE } else { 0 };
    r.cast_as = SUSPEND;
    begin::open(cx, r)
}

/// A creature spell its suspend trigger cast, in slot `si` as object `o`, gained haste "until you lose control
/// of the spell or the permanent it becomes" (CR 702.62a): the effect on the permanent as it enters `dest`,
/// with the time the spell was cast (CR 613.7b), which is the time the spell came to the stack (CR 613.7d).
/// Whether the spell was cast so.
///
/// An effect like any other, so what takes all abilities takes the haste only when it is later (CR 613.7). It
/// goes on while the permanent is phased out, which is no loss of control (CR 702.26d;
/// `control::step::outlasts_phasing`), and once it has ended it doesn't come back with the permanent.
pub(crate) fn entering<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
    dest: u8,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let Some(s) = si.and_then(|i| r.slots.get(i)).copied() else {
        return Ok(false);
    };
    if s.cast_as != SUSPEND
        || dest != zone::battlefield(r.n)
        || prog.face(s.card, s.face).types & crate::control::combat::ty::CREATURE == 0
        || s.status & (status::TOKEN | status::COPY) != 0
        // Engine point (CR 702.62a): wrong, it gains no haste.
        || gx_state::mutant::on("suspend-haste-ignored")
    {
        return Ok(false);
    }
    // Engine point (CR 702.62a): wrong, the haste goes on under another player's control.
    let lasts = if gx_state::mutant::on("suspend-haste-kept") {
        dur::WHILE_ON_BATTLEFIELD
    } else {
        dur::WHILE_CONTROLLED
    };
    // Engine point (CR 613.7b): wrong, the haste is as new as the permanent.
    let cast = (!gx_state::mutant::on("suspend-haste-stamped-late")).then_some(s.timestamp);
    crate::mana::rider::haste_for(cx, o, s.controller(), (lasts, cast))?;
    Ok(true)
}
