//! `gx-core::control::activate::costs::moved`: a cost that moves a permanent
//! the activator chose (`leg::MOVE`, `leg::MOVE_EXILE`, CR 118.3, 602.2b), or
//! that moves the ability's own source (`spell_legs::MOVE_SELF`,
//! `spell_legs::MOVE_SELF_EXILE`, CR 602.2b, 400.3, 406.2), paid at once through
//! `act` under the activation's undo mark. Either way the object leaves before
//! the ability resolves, which reads its last-known information (CR 608.2h).

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use gx_view::derive::{Buffer, ViewId};

use super::emit;

/// Whether a cost leg of kind `k` moves or turns the ability's own source.
pub(super) const fn by_source(k: u8) -> bool {
    matches!(
        k,
        leg::SACRIFICE_SELF
            | spell_legs::MOVE_SELF
            | spell_legs::MOVE_SELF_EXILE
            | spell_legs::UNTAP_SELF
            | spell_legs::EXERT_SELF
    )
}

/// Whether a cost of `ab` takes its own source away as it is paid: sacrificed
/// as "this" ([`leg::SACRIFICE_SELF`], CR 701.21a) or moved to its owner's
/// hand or to exile ([`spell_legs::MOVE_SELF`], [`spell_legs::MOVE_SELF_EXILE`], CR 118.3,
/// 602.2b). The source is then no candidate of another chosen leg (but see [`spent`]), and a mana
/// ability that spends it cannot pay (CR 601.2h): the same two bars
/// [`super::sacrifices_self`] asks for a sacrifice.
pub(crate) fn removes_self(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(is_self)
}

/// Whether leg `l` sacrifices or moves the ability's own source.
fn is_self(l: &Leg) -> bool {
    matches!(
        l.kind,
        leg::SACRIFICE_SELF | spell_legs::MOVE_SELF | spell_legs::MOVE_SELF_EXILE
    )
}

/// Whether the source of `ab` in `slot` is no candidate for what the cost chooses: `ab` gives it up
/// ([`removes_self`]) and cannot tap it first ([`taps_first`]).
#[inline]
pub(in super::super) fn spent<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> bool {
    ab.costs.len() > 1 && removes_self(ab) && !taps_first(cx, (seat, slot), ab)
}

/// Whether the cost of `ab` could tap its source for "tap an untapped creature" and give it up after
/// that (CR 601.2h, 602.2b). The parts are paid in the order they are written in, so the tap has to
/// come first. Only where that one tap is all the cost chooses, without `{T}`, and not for a mana
/// ability, which the potential walks count.
#[inline]
pub(in super::super) fn could_tap_own(ab: &Ability<'_>) -> bool {
    ab.costs.len() > 1 && !ab.mana && !ab.tap && removes_self(ab) && own_tap(ab).is_some()
}

/// The part of the cost of `ab`, which gives up its source, that could tap it first
/// ([`could_tap_own`]).
#[cold]
#[inline(never)]
fn own_tap<'a>(ab: &Ability<'a>) -> Option<&'a Leg> {
    let picks = |l: &&Leg| super::needs_candidates(l.kind) || super::tap::taps(l.kind);
    let mut chosen = ab.costs.iter().filter(picks);
    let (Some(l), None) = (chosen.next(), chosen.next()) else {
        return None;
    };
    let at = |f: &dyn Fn(&Leg) -> bool| ab.costs.iter().position(f);
    // Engine point (CR 601.2h): wrong, what is given up as "this" is not tapped first.
    let never = (l.kind, l.n) != (leg::TAP_UNTAPPED, 1)
        || at(&|x| x.kind == leg::TAP_UNTAPPED) > at(&is_self)
        || gx_state::mutant::on("own-source-never-tapped-first");
    (!never).then_some(l)
}

/// Whether `ab` taps its source first ([`could_tap_own`]) because `seat` has nothing else to tap: then
/// no other cost can want the source, as the ability needs it untapped.
#[cold]
#[inline(never)]
fn taps_first<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> bool {
    if !could_tap_own(ab) {
        return false;
    }
    let Some(l) = own_tap(ab) else {
        return false;
    };
    let mut other = cx.pull(ViewId::Chars).is_err();
    super::each_unordered(cx, l, (seat, slot, true, None, None), |_| {
        other = true;
        false
    });
    !other
}

/// Whether a cost of `ab` needs its source to be there until it is paid: it takes it away
/// ([`removes_self`]), or puts counters on it or removes some (CR 118.3, 602.2b).
pub(crate) fn needs_self(ab: &Ability<'_>) -> bool {
    let counters = |k| matches!(k, leg::ADD_COUNTERS_SELF | leg::REMOVE_COUNTERS_SELF);
    // Engine point (wrong): a source whose counter the cost removes can be sacrificed for its mana.
    let forgets = gx_state::mutant::on("counter-cost-source-given-up");
    removes_self(ab) || !forgets && ab.costs.iter().any(|l| counters(l.kind))
}

/// CR 118.3, 602.2b: a cost that moves `o` to its owner's hand
/// ([`leg::MOVE`], [`spell_legs::MOVE_SELF`], CR 400.3) or to exile
/// ([`leg::MOVE_EXILE`], [`spell_legs::MOVE_SELF_EXILE`], CR 406.2).
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    exile: bool,
) -> Result<(), StepError> {
    let ev = move_row(cx, o, exile);
    emit(cx, f, &ev).map(|_| ())
}

/// The move of `o` that [`pay`] makes.
pub(super) fn move_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    exile: bool,
) -> Event {
    let (owner, n) = {
        let r = cx.g.regions();
        (
            r.slots.get(usize::from(o.slot)).map_or(0, |s| s.owner()),
            r.n,
        )
    };
    let (to, cause) = if exile {
        (zone::exile(n), Cause::Exile)
    } else {
        (zone::hand(usize::from(owner)), Cause::Cost)
    };
    Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), cause)
}

/// The sacrifice of the object `obj` as a `ZoneMove`; the graveyard it names
/// stands for the owner's, since a replacement reads only the zone class.
const fn sacrifice_event(batch: u16, obj: u32) -> Event {
    Event::zone_move(
        batch,
        obj,
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Sacrifice,
    )
}

/// Whether `seat` may sacrifice the source in `slot` as "this": only its
/// controller may (CR 701.21a, 118.3; a resolving payment whose source another
/// seat has taken), and a `class::CANT` replacement that drops the sacrifice
/// makes the cost unpayable (CR 614.17b, 614.17c). A view that cannot be
/// pulled proves no prohibition.
pub(super) fn sacrifice_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    if cx.pull(ViewId::Chars).is_err() {
        return true;
    }
    let taken = gx_view::chars::get(&cx.d.view(), usize::from(slot))
        .is_some_and(|c| c.controller() != seat);
    // Engine point (CR 701.21a): wrong, a payment sacrifices a source another
    // seat controls.
    if taken && !gx_state::mutant::on("payment-sacrifices-taken-source") {
        return false;
    }
    !cant_sacrifice(cx, usize::from(slot))
}

/// Whether a `class::CANT` replacement drops the sacrifice of the permanent in
/// `si` (CR 614.17b, 614.17c). Expects `Chars` pulled.
pub(super) fn cant_sacrifice<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> bool {
    // Engine point (CR 614.17b): wrong, such a cost is payable.
    super::tap::cant_event(cx, si, EventKind::ZoneMove, sacrifice_event)
        && !gx_state::mutant::on("cant-sacrifice-cost-payable")
}

/// CR 701.21a: the object moves to its owner's graveyard, cause sacrifice.
pub(super) fn sacrifice<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<bool, StepError> {
    match sacrifice_row(cx, o) {
        Some(ev) => emit(cx, f, &ev),
        None => Ok(true),
    }
}

/// The move [`sacrifice`] makes of `o`; `None` in a wrong engine that moves nothing.
pub(super) fn sacrifice_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Option<Event> {
    // Engine point (CR 118.10): a sacrificed object stays on the battlefield
    // so the same payment can pay a second cost.
    if gx_state::mutant::on("sacrifice-cost-leaves-object") {
        return None;
    }
    // Engine point (CR 701.21a, 700.4, 111.7): wrong, a token sacrificed to pay
    // a cost ceases to exist on the spot, never put into a graveyard, so no
    // dies ability hears it go.
    if gx_state::mutant::on("cost-sacrificed-token-ceases")
        && (cx.g.regions().slots.get(usize::from(o.slot)))
            .is_some_and(|s| s.status & zone::status::TOKEN != 0)
    {
        let gone = pack_dest(zone::NONE, Pos::Top);
        return Some(Event::zone_move(0, o.to_u32(), gone, Cause::Cease));
    }
    let seat = if gx_state::mutant::on("sacrifice-cost-to-controller") {
        // Engine point (CR 701.21a): a sacrificed permanent goes to its
        // controller's graveyard instead of its owner's.
        let _ = cx.pull(ViewId::Chars);
        gx_view::chars::get(&cx.d.view(), usize::from(o.slot)).map_or(0, |c| c.controller())
    } else {
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map_or(0, |s| s.owner())
    };
    // Engine point (CR 701.21a): wrong, a permanent sacrificed as a cost is exiled.
    let to = if gx_state::mutant::on("sacrifice-cost-exiles-the-permanent") {
        zone::exile(cx.g.regions().n)
    } else {
        zone::graveyard(usize::from(seat))
    };
    let to = pack_dest(to, Pos::Top);
    Some(Event::zone_move(0, o.to_u32(), to, Cause::Sacrifice))
}

/// Pays a chosen move leg (`leg::MOVE`, `leg::MOVE_EXILE`,
/// `spell_legs::EXILE_FROM_GRAVEYARD`, `spell_legs::EXILE_FROM_HAND`,
/// `spell_legs::RETURN_FROM_GRAVEYARD`, `spell_legs::PUT_FROM_HAND_TOP`);
/// returns `Ok(false)` for other legs.
pub(super) fn pay_chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    kind: u8,
) -> Result<bool, StepError> {
    if kind == spell_legs::PUT_FROM_HAND_TOP {
        return pay_library_top(cx, f, o).map(|()| true);
    }
    let Some(exile) = exiles(kind) else {
        return Ok(false);
    };
    pay(cx, f, o, exile)?;
    Ok(true)
}

/// Whether a chosen leg of `kind` exiles what it takes (`false`: it goes to its owner's hand);
/// `None` for a leg that does neither.
pub(super) fn exiles(kind: u8) -> Option<bool> {
    match kind {
        leg::MOVE => Some(false),
        leg::MOVE_EXILE
        | spell_legs::EXILE_FROM_GRAVEYARD
        | spell_legs::EXILE_FROM_HAND
        | spell_legs::CRAFT_EXILE => Some(true),
        spell_legs::RETURN_FROM_GRAVEYARD => Some(gx_state::mutant::on("yard-return-to-exile")),
        _ => None,
    }
}

/// CR 118.3, 400.3, 602.2b: puts `o` from hand onto the top of its owner's library.
fn pay_library_top<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<(), StepError> {
    let owner =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map_or(0, |s| s.owner());
    let (to, pos, cause) = if gx_state::mutant::on("put-from-hand-top-discards") {
        (
            zone::graveyard(usize::from(owner)),
            Pos::Top,
            Cause::Discard,
        )
    } else if gx_state::mutant::on("put-from-hand-top-to-bottom") {
        (zone::library(usize::from(owner)), Pos::Bottom, Cause::Cost)
    } else {
        (zone::library(usize::from(owner)), Pos::Top, Cause::Cost)
    };
    emit(
        cx,
        f,
        &Event::zone_move(0, o.to_u32(), pack_dest(to, pos), cause),
    )
    .map(|_| ())
}
