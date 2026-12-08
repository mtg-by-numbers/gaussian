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
//!   to give it haste ([`haste_row`]).
//!
//! Cost: cold; reached only by a program with a suspend card.

use gx_prog::spell::{Pips, Timing};
use gx_state::event::{Event, EventKind as K};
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
    let sorcery = spell.timing == Timing::Sorcery
        && printed.keywords & gx_view::chars::kw::FLASH == 0
        && !gx_state::mutant::on("suspend-any-time");
    if sorcery {
        let active = super::header_byte(
            cx.g,
            core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, active),
        );
        let open = active == seat && stack_empty(cx.g) && main_phase(cx.g);
        if !open && !super::flash::ok(cx, seat, (card, 0))? {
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
    if gx_state::store::resolve(cx.g.regions().slots, card).is_none()
        || crate::control::priority::split_second(cx)
    {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let Some(spell) = super::faces::spell_at(cx.g, prog, card.slot, face) else {
        return Ok(());
    };
    let Some(id) =
        cx.g.regions()
            .slots
            .get(usize::from(card.slot))
            .map(|s| s.card)
    else {
        return Ok(());
    };
    let printed = prog.face(id, face);
    // CR 118.6a: a cast that pays a mana cost the face lacks is no cast.
    if printed.types & UNCASTABLE != 0
        || (!free && printed.no_cost)
        || !super::candidates::targets_feasible(cx, &spell, card.slot, seat)?
        || !super::legend::legendary_allowed(cx, seat, printed.types, printed.supertypes)?
    {
        return Ok(());
    }
    let mut r = begin::prepare(cx, seat, super::faces::arg(card.slot, face, mode))?;
    r.flags = if free { flag::FREE } else { 0 };
    r.cast_as = SUSPEND;
    begin::open(cx, r)
}

/// The suspend mark's `LinkSet` for the permanent spell in slot `si`, object
/// `o`, entering `dest` (the battlefield) as it resolves: a creature spell its suspend
/// trigger cast gains haste (CR 702.62a). The row names the object the move
/// makes (CR 400.7) and rides in the move's batch; `None` for any other spell.
pub(crate) fn haste_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
    dest: u8,
) -> Option<Event> {
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let s = r.slots.get(si?).copied()?;
    let creature = prog.face(s.card, s.face).types & crate::control::combat::ty::CREATURE != 0;
    if dest != zone::battlefield(r.n)
        || s.cast_as != SUSPEND
        || !creature
        || s.status & (status::TOKEN | status::COPY) != 0
    {
        return None;
    }
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    let link = u32::from(crate::marks::link::SUSPEND_HASTE);
    Some(
        Event::new(K::LinkSet, 0)
            .with_a(me.to_u32())
            .with_b(link | 1 << 16),
    )
}

/// The row that ends suspend's haste on permanent `obj` as a `ControlChange`
/// in batch `batch` moves it (CR 702.62a: "until you lose control of ... the
/// permanent it becomes"): its suspend mark set to 0. `None` when `obj` has
/// no live suspend mark with haste; one flag test for a program with no
/// suspend card.
pub(crate) fn haste_lost<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    (obj, batch): (u32, u16),
) -> Option<Event> {
    if !prog.has_suspend() || gx_state::mutant::on("suspend-haste-kept") {
        return None;
    }
    let link = crate::marks::link::SUSPEND_HASTE;
    let r = g.regions();
    let live = crate::marks::used_rows(r.links_free, r.links.len()).any(|i| {
        r.links
            .get(i)
            .is_some_and(|rec| rec.owner == obj && rec.link == link && rec.value == 1)
    });
    live.then(|| {
        Event::new(K::LinkSet, batch)
            .with_a(obj)
            .with_b(u32::from(link))
    })
}
