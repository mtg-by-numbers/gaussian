//! `gx-core::control::activate::costs::pick`: which objects may pay a chosen or tap leg
//! (CR 602.2b, 118.3, 701.4a): the candidate test ([`fits`]), the zone's slot pool, the walk
//! over the candidates ([`each`]) and Hall's condition over the legs of one pool
//! ([`pool_ok`]). Moved out of [`super`] unchanged.
//!
//! Cost: one walk over the zone's segment per leg, never every slot. A walk
//! borrows the store and the view once; only when a replacement watches the
//! payment does each candidate ask for them again (CR 614.17b).

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind, Regions};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, View, ViewId};

use super::super::super::combat::{SlotSet, members};
use super::super::super::{Ctx, FrameKind, GameStore};
use super::super::SLOT_WORDS;
use super::outer::{self, Further};
use super::{Outer, POOL_LEGS, moved, power_x, tap, yard};

/// Who pays: the activator, the source slot, whether the source is removed
/// as "this" (no candidate for another leg, [`removes_self`]), and a slot to
/// count as already gone, or kept for an enclosing cost ([`Outer`], [`lost`]).
/// The last slot is one a mana ability has tapped: no candidate of a tap leg.
pub(in super::super) type Who = (u8, u16, bool, Option<Outer>, Option<u16>);

/// Loop-invariant filter context prepared once per leg walk ([`fit_ctx`]).
struct FitCtx {
    fx: FilterCx,
    n: usize,
    exclude_me: bool,
    taps: bool,
    /// The spell whose payment tapped permanents for convoke or improvise,
    /// none of which a leg that gives its objects up may take (0: none,
    /// `cast::convoke::spent`, CR 601.2g, 601.2h).
    spent: u32,
    /// The sources the payments around this one still need (CR 118.3, 601.2g).
    further: Further,
    /// Whether the walk leaves any object out whatever it is ([`left_out`]): asked once for each
    /// candidate, and false in nearly every walk.
    leaves_out: bool,
    /// Some replacement watches the event that pays the leg, so it may be one
    /// that can't happen to a candidate (CR 614.17b); asked once, not for each.
    watched: bool,
}

fn fit_ctx<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    (seat, me, no_me, gone, tapped): Who,
) -> FitCtx {
    let (n, src) = {
        let r = cx.g.regions();
        let src = r.slots.get(usize::from(me)).map_or(0, |s| {
            ObjRef {
                slot: me,
                incarnation: s.incarnation,
            }
            .to_u32()
        });
        (r.n, src)
    };
    let mut fx = FilterCx {
        controller: seat,
        // Engine point (CR 109.2, 602.2b): "another" reads no source.
        source: if gx_state::mutant::on("cost-source-unread") {
            u32::MAX
        } else {
            src
        },
        attached: if l.filter.reads_attached() && !gx_state::mutant::on("cost-attached-unread") {
            crate::trigger::attached_of(cx.g.regions().slots, src)
        } else {
            0
        },
        source_card: yard::source_card(cx.g, &l.filter, src),
        protector: crate::chosen::protector_cx(cx.g, &l.filter, src),
        source_name: crate::filter_cx::source_name(
            cx.g,
            &cx.d.view(),
            cx.env.derive.prog,
            &l.filter,
            src,
            0,
        ),
        ..FilterCx::default()
    };
    // CR 607.2: the ability's source's own choice, read only for an atom that
    // asks for it.
    if l.filter.reads_chosen() {
        crate::chosen::fill_cx(cx.g, &mut fx);
    }
    // CR 107.3a, 602.2b: the announced X, or none before it (any X may pay).
    if l.filter.reads_x() && !gx_state::mutant::on("cost-x-unread") {
        fx.x = cx.cost_x;
    }
    let taps = tap::taps(l.kind);
    let watched = if taps {
        tap::cant_watched(cx, EventKind::Tap)
    } else {
        gives_watched(cx, l.kind)
    };
    let spent = if taps { 0 } else { tapped_to_pay(cx, l) };
    let further = around(cx, me, l);
    let exclude_me = no_me
        || matches!(l.kind, leg::SACRIFICE_OTHER)
        || spell_legs::taps_power(l.kind)
        || power_x::records(l.kind).is_some_and(|(_, other)| other);
    FitCtx {
        fx,
        n,
        spent,
        leaves_out: exclude_me
            || gone.is_some()
            || (tapped.is_some() && taps)
            || spent != 0
            || further.iter().any(Option::is_some),
        further,
        exclude_me,
        taps,
        watched,
    }
}

/// The spell whose open payment tapped permanents for convoke or improvise that leg `l`, no tap
/// leg, may not take ([`FitCtx::spent`]); 0 for none. A leg that gives its objects up takes none of
/// them (CR 601.2g, 601.2h); a counter leg keeps them. A condition or a reduction takes nothing: a
/// tapped permanent is still controlled and counts (CR 602.5b, 601.2f, 702.51a).
#[inline(always)]
fn tapped_to_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
) -> u32 {
    if matches!(
        l.kind,
        spell_legs::BLIGHT | spell_legs::REMOVE_COUNTERS_FROM | spell_legs::BEHOLD
    ) {
        return 0;
    }
    let spell = crate::control::cast::convoke::spent::walk_owner(cx);
    // Engine point (CR 602.5b, 601.2f): wrong, neither counts them.
    if spell != 0
        && crate::control::question::passive(l)
        && !gx_state::mutant::on("tap-paid-counts-for-nothing")
    {
        return 0;
    }
    spell
}

/// The sources that the payments around the one open now still need, for leg `l` of an ability of
/// the permanent in `me` ([`outer::further`]). Only a mana ability has payments around its own,
/// each an `Activate` frame. A condition or a reduction takes nothing (CR 602.5b, 601.2f): what
/// another cost still needs counts for it.
#[inline(always)]
fn around<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    l: &Leg,
) -> Further {
    // Engine point (CR 602.5b, 601.2f): wrong, neither counts it.
    let takes = || {
        !crate::control::question::passive(l)
            || gx_state::mutant::on("outer-source-counts-for-nothing")
    };
    match cx
        .top()
        .filter(|t| t.kind == FrameKind::Activate && takes())
    {
        top @ Some(_) => outer::further(cx, top, Some((me, l))),
        None => Further::default(),
    }
}

/// Whether the object in `si` may pay leg `l` for `seat` with source
/// `me`: a permanent it controls (layer 2) for a sacrifice, never the
/// source for "another", a card in its hand for a discard, that passes the
/// leg's filter; never phased out (CR 702.26b). With `no_me` (the ability
/// sacrifices or moves its source as "this") the source is no candidate for
/// any leg.
pub(super) fn fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
    si: usize,
) -> bool {
    let fcx = fit_ctx(cx, l, who);
    fits_in(cx, l, who, &fcx, si)
}

/// [`fits`] with the walk's context, for a walk that may have to ask whether the
/// payment can happen (`fcx.watched`).
fn fits_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
    fcx: &FitCtx,
    si: usize,
) -> bool {
    if !in_place(&cx.g.regions(), l, who, fcx, si) {
        return false;
    }
    // CR 101.2, 614.17c: a replacement that keeps the permanent untapped makes
    // the tap the cost would pay no tap at all, so it is no candidate and adds
    // no power, as `cast::convoke` decides for its own taps.
    // Engine point (CR 614.17b): a cost holding a tap that can't happen is payable.
    if fcx.watched
        && fcx.taps
        && tap::cant_tap(cx, si)
        && !gx_state::mutant::on("cant-tap-cost-payable")
    {
        return false;
    }
    if fcx.watched && !fcx.taps && cant_give(cx, (l.kind, l.n), si, who.0) {
        return false;
    }
    let prog = cx.env.derive.prog;
    passes(prog, (&cx.g.regions(), &cx.d.view()), l, who, fcx, si)
}

/// Whether the walk leaves out the object in `si` whatever it is: one of the slots `who` names, or
/// one that a payment open now still needs or tapped to pay ([`FitCtx::further`],
/// [`FitCtx::spent`]).
#[inline(never)]
fn left_out<M>(r: &Regions<'_, M>, (_, me, _, gone, tapped): Who, fcx: &FitCtx, si: usize) -> bool {
    gone.is_some_and(|g| g.refuses(si, fcx.taps))
        || (tapped.is_some_and(|t| usize::from(t) == si) && fcx.taps)
        || (fcx.exclude_me && si == usize::from(me))
        || (fcx.further.iter().flatten()).any(|(g, _)| g.refuses(si, fcx.taps))
        || (fcx.spent != 0 && crate::control::cast::convoke::spent::has(r, fcx.spent, si))
}

/// Whether the object in `si` is where leg `l` takes its objects from, phased
/// in, untapped for a tap leg, and none of the slots `who` leaves out.
#[inline(always)]
fn in_place<M>(r: &Regions<'_, M>, l: &Leg, who: Who, fcx: &FitCtx, si: usize) -> bool {
    if fcx.leaves_out && left_out(r, who, fcx, si) {
        return false;
    }
    let Some(s) = r.slots.get(si) else {
        return false;
    };
    // A tap cost needs an untapped permanent (CR 602.2b, 702.122a); no
    // summoning sickness test applies, since the tap is not its own `{T}`
    // (CR 302.6).
    let barred = if fcx.taps {
        // Engine point (CR 118.3): wrong, a tapped permanent is tapped again.
        if gx_state::mutant::on("tap-cost-takes-a-tapped-permanent") {
            status::PHASED_OUT
        } else {
            status::PHASED_OUT | status::TAPPED
        }
    // Engine point (CR 701.21a): wrong, a tapped permanent can't be sacrificed.
    } else if sacrifices(l.kind) && gx_state::mutant::on("sacrifice-cost-needs-an-untapped-one") {
        status::PHASED_OUT | status::TAPPED
    } else {
        status::PHASED_OUT
    };
    s.status & barred == 0 && yard::in_zone(l.kind, s.zone, who.0, fcx.n)
}

/// Whether the object in `si`, [`in_place`], is the payer's where the leg asks
/// for that and passes the leg's filter.
#[inline(always)]
fn passes<M>(
    prog: &dyn Program,
    at: (&Regions<'_, M>, &View<'_>),
    l: &Leg,
    who: Who,
    fcx: &FitCtx,
    si: usize,
) -> bool {
    window(prog, at, l, who, fcx, (si, None)) != 0
}

/// [`passes`] as a set of X (CR 107.3a, 601.2c): bit j of the result is X =
/// `base + j` when `base` is given, each atom that reads X taken as
/// [`pf::x_mask_from`] takes it; else bit 0 is whether the object passes.
#[inline(always)]
fn window<M>(
    prog: &dyn Program,
    (r, v): (&Regions<'_, M>, &View<'_>),
    l: &Leg,
    (seat, ..): Who,
    fcx: &FitCtx,
    (si, base): (usize, Option<u16>),
) -> u64 {
    let (Some(s), Some(e)) = (r.slots.get(si), gx_view::chars::get(v, si)) else {
        return 0;
    };
    if yard::controlled(l.kind, s.zone, fcx.n) && e.controller() != seat {
        return 0;
    }
    // CR 122.8, 602.2b: only a permanent holding the counters can pay.
    if l.kind == spell_legs::REMOVE_COUNTERS_FROM && !super::kw::holds(l, r.counter_spill, s) {
        return 0;
    }
    // CR 701.61a: the forage's filter tests the Food, never a graveyard card.
    if l.kind == spell_legs::FORAGE && s.zone != zone::battlefield(fcx.n) {
        return !0;
    }
    let obj = ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    }
    .to_u32();
    let mut c = gx_view::chars::candidate(prog, &e, obj, &l.filter, Some(s));
    if l.filter.reads_counters() {
        // CR 122.1: "activate only if this has N counters".
        gx_view::chars::fill_counters(&mut c, &l.filter, r.counter_spill, Some(s));
        // CR 700.9: "a modified creature". Engine point: never modified.
        if !gx_state::mutant::on("act-worn-unfilled") {
            gx_view::chars::fill_worn(
                &mut c,
                &l.filter,
                (v, prog),
                (r.slots, r.counter_spill),
                (si, seat),
            );
        }
    }
    if l.filter.reads_defender() {
        c.defender = crate::control::combat::defender_code(r, v, si, seat, &l.filter);
        c.blocked_by = crate::control::combat::blocked_by_bits(r, &l.filter, obj, &fcx.fx, 0);
        c.turn_history = crate::facts::turn_history_of(r, si);
        c.blocked_by |= crate::facts::arrived_of(r, si);
    }
    match base {
        None => u64::from(pf::test(&l.filter, &c, &fcx.fx)),
        Some(b) => pf::x_mask_from(&l.filter, &c, &fcx.fx, b),
    }
}

/// The X values `base` and up (64 of them, CR 107.3a, 601.2c) at which some
/// object may pay leg `l` for `who`: each candidate's [`window`], ORed.
pub(in super::super) fn x_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
    base: u16,
) -> u64 {
    if cx.pull(ViewId::Chars).is_err() {
        return 0;
    }
    let set = pool(cx, l, who.0);
    let fcx = fit_ctx(cx, l, who);
    let (prog, r, v) = (cx.env.derive.prog, cx.g.regions(), cx.d.view());
    let mut m = 0;
    for si in members(&set, 0) {
        if in_place(&r, l, who, &fcx, si) {
            m |= window(prog, (&r, &v), l, who, &fcx, (si, Some(base)));
        }
    }
    m
}

/// Whether leg kind `k` pays by exiling the chosen object (CR 406.2).
const fn exiles(k: u8) -> bool {
    matches!(
        k,
        leg::MOVE_EXILE
            | spell_legs::EXILE_FROM_GRAVEYARD
            | spell_legs::EXILE_FROM_HAND
            | spell_legs::COLLECT_EVIDENCE
            | spell_legs::CRAFT_EXILE
    )
}

/// Whether leg kind `k` pays by sacrificing the chosen permanent (CR 701.21a).
pub(super) const fn sacrifices(k: u8) -> bool {
    matches!(k, leg::SACRIFICE | leg::SACRIFICE_OTHER)
}

/// The event by which leg kind `k` is paid with what is chosen, when [`cant_give`] can ask
/// about it: a zone move, or the counters put or taken.
const fn event_of(k: u8) -> Option<EventKind> {
    match k {
        spell_legs::BLIGHT => Some(EventKind::AddCounters),
        spell_legs::REMOVE_COUNTERS_FROM => Some(EventKind::RemoveCounters),
        k if exiles(k) || sacrifices(k) || k == leg::DISCARD => Some(EventKind::ZoneMove),
        _ => None,
    }
}

/// Whether leg kind `k` discards, sacrifices or exiles what is chosen, or puts or takes
/// its counters, and some replacement watches that event, so that [`cant_give`] has to be
/// asked. A program without a card that forbids such an event (`Program::has_cant_move`)
/// does not pull the index for it.
pub(in crate::control) fn gives_watched<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    k: u8,
) -> bool {
    event_of(k).is_some_and(|e| cx.env.derive.prog.has_cant_move() && tap::cant_watched(cx, e))
}

/// Whether the discard, sacrifice, exile or counters by which `seat` would pay a leg of
/// kind `k` and number `n` with the object in `si` can't happen, so that it is no
/// candidate (CR 614.17b, 601.2h). Expects `Chars` pulled.
pub(in crate::control) fn cant_give<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (k, n): (u8, u16),
    si: usize,
    seat: u8,
) -> bool {
    // Engine points (CR 614.17b): such a cost is payable.
    if k == leg::DISCARD {
        tap::cant_discard(cx, si, seat) && !gx_state::mutant::on("cant-discard-cost-payable")
    } else if sacrifices(k) {
        moved::cant_sacrifice(cx, si)
    } else if super::kw::pays(k) {
        super::kw::cant_pay(cx, (k, n), si, seat)
    } else {
        exiles(k) && cant_exile(cx, si) && !gx_state::mutant::on("cant-exile-cost-payable")
    }
}

/// Whether a `class::CANT` replacement drops the exile of the object in `si`
/// (CR 614.17b, 614.17c): the zone move [`super::moved::pay`] would emit.
fn cant_exile<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> bool {
    let to = zone::pack_dest(zone::exile(cx.g.regions().n), zone::Pos::Top);
    tap::cant_event(cx, si, EventKind::ZoneMove, |b, o| {
        Event::zone_move(b, o, to, zone::Cause::Exile)
    })
}

/// The slots of the zone leg `l` draws from for `seat`, as a bit set: the
/// battlefield for a sacrifice, `seat`'s hand for a discard. Built from the
/// zone's segment (top first, not ascending), so walking the set with
/// [`members`] is ascending slot order with no sort and no slot scan.
#[inline(never)]
pub(super) fn pool<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    seat: u8,
) -> SlotSet {
    let mut set = [0u32; SLOT_WORDS];
    let r = cx.g.regions();
    let z = yard::zone_of(l.kind, seat, r.n);
    // CR 701.4a: a behold leg also reads the payer's hand.
    let hand = (l.kind == spell_legs::BEHOLD).then(|| zone::hand(usize::from(seat)));
    // CR 701.61a: a forage leg also reads the payer's graveyard.
    let hand = hand.or_else(|| {
        matches!(l.kind, spell_legs::FORAGE | spell_legs::CRAFT_EXILE)
            .then(|| zone::graveyard(usize::from(seat)))
    });
    for z in core::iter::once(z).chain(hand) {
        for &slot in zone::segment(r.order, r.zones, r.index, z) {
            if let Some(w) = set.get_mut(usize::from(slot) / 32) {
                *w |= 1 << (slot % 32);
            }
        }
    }
    set
}

/// Calls `f` with each slot that may pay leg `l` for `seat`, ascending,
/// until it returns false. Every caller pulls `chars` first (the cost stage
/// and its listing do), so a pull error here is a caller bug, not a stall.
pub(super) fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
    mut f: impl FnMut(u16) -> bool,
) {
    if cx.pull(ViewId::Chars).is_err() {
        debug_assert!(false, "costs::each: Chars not pulled by the caller");
        return;
    }
    let set = pool(cx, l, who.0);
    let fcx = fit_ctx(cx, l, who);
    if !fcx.watched {
        let (prog, r, v) = (cx.env.derive.prog, cx.g.regions(), cx.d.view());
        for si in members(&set, 0) {
            if in_place(&r, l, who, &fcx, si)
                && passes(prog, (&r, &v), l, who, &fcx, si)
                && !f(si as u16)
            {
                return;
            }
        }
        return;
    }
    for si in members(&set, 0) {
        if fits_in(cx, l, who, &fcx, si) && !f(si as u16) {
            return;
        }
    }
}

/// Calls `f` with each slot that may pay leg `l` for `seat` in zone-segment
/// order (no 160-byte [`SlotSet`] build/scan), for callers that count or fill
/// a set without needing ascending order.
pub(in super::super) fn each_unordered<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
    mut f: impl FnMut(u16) -> bool,
) {
    if cx.pull(ViewId::Chars).is_err() {
        debug_assert!(
            false,
            "costs::each_unordered: Chars not pulled by the caller"
        );
        return;
    }
    let fcx = fit_ctx(cx, l, who);
    let z0 = yard::zone_of(l.kind, who.0, fcx.n);
    let z1 = (l.kind == spell_legs::BEHOLD).then(|| zone::hand(usize::from(who.0)));
    let z1 = z1.or_else(|| {
        matches!(l.kind, spell_legs::FORAGE | spell_legs::CRAFT_EXILE)
            .then(|| zone::graveyard(usize::from(who.0)))
    });
    if !fcx.watched {
        let (prog, r, v) = (cx.env.derive.prog, cx.g.regions(), cx.d.view());
        for z in core::iter::once(z0).chain(z1) {
            for &slot in zone::segment(r.order, r.zones, r.index, z) {
                let si = usize::from(slot);
                if in_place(&r, l, who, &fcx, si)
                    && passes(prog, (&r, &v), l, who, &fcx, si)
                    && !f(slot)
                {
                    return;
                }
            }
        }
        return;
    }
    for z in core::iter::once(z0).chain(z1) {
        let len = {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, z).len()
        };
        for idx in 0..len {
            let slot = {
                let r = cx.g.regions();
                let Some(&slot) = zone::segment(r.order, r.zones, r.index, z).get(idx) else {
                    break;
                };
                slot
            };
            if fits_in(cx, l, who, &fcx, usize::from(slot)) && !f(slot) {
                return;
            }
        }
    }
}

/// Whether leg kind `k` takes chosen objects.
pub(super) const fn chosen(k: u8) -> bool {
    matches!(
        k,
        leg::SACRIFICE
            | leg::SACRIFICE_OTHER
            | leg::DISCARD
            | leg::MOVE
            | leg::MOVE_EXILE
            | spell_legs::EXILE_FROM_GRAVEYARD
            | spell_legs::RETURN_FROM_GRAVEYARD
            | spell_legs::EXILE_FROM_HAND
            | spell_legs::PUT_FROM_HAND_TOP
            | spell_legs::BEHOLD
            | spell_legs::BLIGHT
            | spell_legs::FORAGE
            | spell_legs::CRAFT_EXILE
            | spell_legs::REMOVE_COUNTERS_FROM
    ) || power_x::records(k).is_some()
}

/// Whether leg kind `k` needs candidates of its own: the chosen legs and the
/// tap legs (CR 602.2b, 702.122a). A mana ability that spends one of them
/// leaves such a leg short, as it does a sacrifice leg ([`lost`]).
pub(in super::super) const fn needs_candidates(k: u8) -> bool {
    chosen(k) || tap::taps(k)
}

/// Whether some slot of `set` may pay leg `l` ([`fits`]), the first found.
pub(super) fn any_fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
    set: &SlotSet,
) -> bool {
    if set.iter().all(|&w| w == 0) {
        return false;
    }
    let fcx = fit_ctx(cx, l, who);
    members(set, 0).any(|si| fits_in(cx, l, who, &fcx, si))
}

/// The slots that may pay leg `l`, as a set.
pub(super) fn fit_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
) -> SlotSet {
    let mut set = [0u32; SLOT_WORDS];
    each_unordered(cx, l, who, |si| {
        if let Some(w) = set.get_mut(usize::from(si) / 32) {
            *w |= 1 << (si % 32);
        }
        true
    });
    set
}

/// Whether the single chosen leg `l` has enough fitting objects for `who`.
pub(super) fn one_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
) -> bool {
    if l.kind == spell_legs::PUT_FROM_HAND_TOP
        && gx_state::mutant::on("put-from-hand-top-unpayable-offered")
    {
        return true;
    }
    let mut k = 0u16;
    each_unordered(cx, l, who, |_| {
        k += 1;
        k < super::kw::picks(l)
    });
    k >= super::kw::picks(l)
}

/// Hall's condition over the chosen legs of one pool (CR 602.2b, 118.3):
/// for every non-empty subset of them, the slots fitting at least one of its
/// legs number at least the sum of their counts, a slot counted once. Exact
/// for up to [`POOL_LEGS`] legs; with more it is false (no compiled card has
/// more).
#[inline(never)]
pub(super) fn pool_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: Who,
    legs: &[Leg],
    class: u8,
) -> bool {
    let mut sets = [[0u32; SLOT_WORDS]; POOL_LEGS];
    let mut need = [0u32; POOL_LEGS];
    let mut m = 0;
    for l in legs
        .iter()
        .filter(|l| chosen(l.kind) && yard::class(l.kind) == class)
    {
        let (Some(s), Some(n)) = (sets.get_mut(m), need.get_mut(m)) else {
            return false;
        };
        *s = fit_set(cx, l, who);
        *n = u32::from(super::kw::picks(l));
        m += 1;
    }
    (1usize..1 << m).all(|sub| {
        let mut union = [0u32; SLOT_WORDS];
        let mut want = 0;
        for (i, (s, &n)) in sets.iter().zip(&need).enumerate().take(m) {
            if sub >> i & 1 != 0 {
                want += n;
                for (u, &w) in union.iter_mut().zip(s) {
                    *u |= w;
                }
            }
        }
        union.iter().map(|w| w.count_ones()).sum::<u32>() >= want
    })
}
