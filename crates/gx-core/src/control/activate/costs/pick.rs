//! `gx-core::control::activate::costs::pick`: which objects may pay a chosen or tap leg
//! (CR 602.2b, 118.3, 701.4a): the candidate test ([`fits`]), the zone's slot pool, the walk
//! over the candidates ([`each`]) and Hall's condition over the legs of one pool
//! ([`pool_ok`]). Moved out of [`super`] unchanged.
//!
//! Cost: one walk over the zone's segment per leg, never every slot. A walk
//! borrows the store and the view once; only when a replacement watches the
//! payment does each candidate ask for them again (CR 614.17b).

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::part::{Does, Part, Takes, To, flag};
use gx_prog::player_rule::unpaid;
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{EventKind, Regions};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, View, ViewId};

use super::super::super::choose::rule;
use super::super::super::combat::{SlotSet, members};
use super::super::super::{Ctx, FrameKind, GameStore, player_rules};
use super::super::SLOT_WORDS;
use super::outer::{self, Further};
use super::{Outer, POOL_LEGS, Whose, event, tap, yard};

/// Who pays: the activator, the source slot, whether the source is removed
/// as "this" (no candidate for another leg, [`removes_self`]), and a slot to
/// count as already gone, or kept for an enclosing cost ([`Outer`], [`lost`]).
/// The last slot is one that `{T}` or a mana ability has tapped: no candidate of a tap leg.
pub(in super::super) type Who = (u8, u16, bool, Option<Outer>, Option<u16>);

/// Loop-invariant filter context prepared once per leg walk ([`fit_ctx`]).
struct FitCtx {
    fx: FilterCx,
    n: usize,
    exclude_me: bool,
    /// The leg's entry.
    p: Part,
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
    /// Who causes that event.
    whose: Whose,
    /// The status bits that keep an object from paying: asked once, as they are the same for every candidate.
    barred: u16,
    /// A permanent pays only for the player who controls it ([`yard::controlled`]).
    mine: bool,
    /// What an object that lacks it fails the leg's filter for, before a candidate is made of it.
    subtype: Option<pf::Atom>,
}

fn fit_ctx<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    (seat, me, no_me, gone, tapped): Who,
) -> FitCtx {
    let (n, src) = {
        let r = cx.g.regions();
        let src = r.slots.get(usize::from(me)).map_or(0, |s| {
            let (slot, incarnation) = (me, s.incarnation);
            ObjRef { slot, incarnation }.to_u32()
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
    // CR 113.10, 201.5a, 602.2b: the object that gave the ability, for a part that takes it.
    if gx_prog::spell::names_the_giver(&l.filter) {
        fx.event_object = super::grant::taken(cx, me);
    }
    let p = l.part();
    let taps = p.taps();
    let watched = if taps {
        // CR 702.122d: whether a creature may crew is asked of each, too.
        tap::cant_watched(cx, EventKind::Tap)
            || l.kind == leg::TAP_POWER && player_rules::may_ban(cx.env.derive.prog)
    } else {
        event::gives_watched(cx, l.kind)
    };
    let whose = if watched && !taps {
        event::whose(cx, (me, l))
    } else {
        Whose::Now
    };
    let spent = if taps { 0 } else { tapped_to_pay(cx, l) };
    let further = around(cx, me, l);
    // CR 601.2h: its counters are paid before the source is given up.
    let exclude_me = no_me && !p.among() || p.has(flag::OTHER);
    FitCtx {
        barred: barred(p, taps),
        mine: yard::controlled(p, zone::battlefield(n), n),
        subtype: l.filter.asks_subtype().copied(),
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
        p,
        taps,
        watched,
        whose,
    }
}

/// The status bits that keep an object from paying the part `p`, which taps what it takes when `taps`
/// ([`FitCtx::barred`]). A tap cost needs an untapped permanent (CR 602.2b, 702.122a); no summoning
/// sickness test applies, since the tap is not its own `{T}` (CR 302.6).
fn barred(p: Part, taps: bool) -> u16 {
    if taps {
        // Engine point (CR 118.3): wrong, a tapped permanent is tapped again.
        if gx_state::mutant::on("tap-cost-takes-a-tapped-permanent") {
            status::PHASED_OUT
        } else {
            status::PHASED_OUT | status::TAPPED
        }
    // Engine point (CR 701.21a): wrong, a tapped permanent can't be sacrificed.
    } else if p.to == To::Sacrificed && gx_state::mutant::on("sacrifice-cost-needs-an-untapped-one")
    {
        status::PHASED_OUT | status::TAPPED
    } else {
        status::PHASED_OUT
    }
}

/// The spell whose open payment tapped permanents for convoke or improvise that leg `l`, no tap
/// leg, may not take ([`FitCtx::spent`]); 0 for none. A leg that gives its objects up takes none of
/// them (CR 601.2g, 601.2h); a counter leg keeps them. A condition takes nothing: a
/// tapped permanent is still controlled and counts (CR 602.5b, 702.51a).
#[inline(always)]
fn tapped_to_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
) -> u32 {
    if matches!(
        l.part().does,
        Does::Put | Does::Take | Does::Show | Does::Untap
    ) {
        return 0;
    }
    let spell = crate::control::cast::convoke::spent::walk_owner(cx);
    // Engine point (CR 602.5b): wrong, it does not count them.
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
/// each an `Activate` frame. A condition takes nothing (CR 602.5b): what
/// another cost still needs counts for it.
#[inline(always)]
fn around<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    l: &Leg,
) -> Further {
    // Engine point (CR 602.5b): wrong, it does not count it.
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
pub(in super::super) fn fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
    if !in_place(&cx.g.regions(), who, fcx, si) {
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
    if fcx.watched && !fcx.taps && event::cant_give(cx, (l.kind, l.n), si, (who.0, fcx.whose)) {
        return false;
    }
    let prog = cx.env.derive.prog;
    // CR 101.2, 702.122d: a creature that can't crew is not tapped for a crew cost; saddle is no crew.
    if l.kind == leg::TAP_POWER
        && player_rules::cant_pay_part(prog, cx.g, &cx.d.view(), (unpaid::CREW, si))
    {
        return false;
    }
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

/// Whether the object in `si` is where the leg takes its objects from, phased
/// in, untapped for a tap leg, and none of the slots `who` leaves out.
#[inline(always)]
fn in_place<M>(r: &Regions<'_, M>, who: Who, fcx: &FitCtx, si: usize) -> bool {
    if fcx.leaves_out && left_out(r, who, fcx, si) {
        return false;
    }
    let Some(s) = r.slots.get(si) else {
        return false;
    };
    // CR 701.26b: only a tapped permanent untaps; one that `{T}` or a mana ability taps first is tapped by then.
    if fcx.p.does == Does::Untap
        && s.status & status::TAPPED == 0
        && !who.4.is_some_and(|t| usize::from(t) == si)
        && !gx_state::mutant::on("untap-cost-takes-an-untapped-one")
    {
        return false;
    }
    s.status & fcx.barred == 0 && yard::takes_from(fcx.p, s, who.0, fcx.n)
}

/// Whether the permanent in `si` is controlled by another player than `seat`. Most permanents a walk
/// meets are: where the payer must control what pays ([`FitCtx::mine`]), a walk asks this first, of the
/// one byte that says it, and reads nothing else of such a permanent ([`window`] asks it again of the
/// others, with their entry).
#[inline(always)]
fn another_players(v: &View<'_>, seat: u8, si: usize) -> bool {
    gx_view::chars::controller_at(v, si).is_some_and(|c| c != seat)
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
    if fcx.mine && s.zone == zone::battlefield(fcx.n) && e.controller() != seat {
        return 0;
    }
    // CR 701.3d: only what is attached becomes unattached.
    // Engine point (CR 701.3d): wrong, only who controls it can unattach it.
    if fcx.p.does == Does::Unattach
        && (s.attached == ObjRef::NONE.to_u32()
            || e.controller() != seat && gx_state::mutant::on("unattach-cost-needs-control"))
    {
        return 0;
    }
    // CR 122.8, 602.2b: only a permanent holding the counters can pay.
    if fcx.p.does == Does::Take && !super::kw::holds(l, r.counter_spill, s) {
        return 0;
    }
    // CR 701.61a: the forage's filter tests the Food, never a graveyard card.
    if l.kind == spell_legs::FORAGE && s.zone != zone::battlefield(fcx.n) {
        return !0;
    }
    let lacks = |a| gx_view::chars::lacks_subtype(prog, &e, &l.filter, a);
    if fcx.subtype.as_ref().is_some_and(lacks) {
        return 0;
    }
    let (slot, incarnation) = (si as u16, s.incarnation);
    let obj = ObjRef { slot, incarnation }.to_u32();
    let mut c = gx_view::chars::candidate(prog, &e, obj, &l.filter, Some(s));
    if l.filter.reads_counters() {
        // CR 122.1: "activate only if this has N counters". Engine point: none are seen.
        if !gx_state::mutant::on("cost-counters-unread") {
            gx_view::chars::fill_counters(&mut c, &l.filter, r.counter_spill, Some(s));
        }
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
        crate::facts::fill_object_facts(&mut c, r, si);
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
        if in_place(&r, who, &fcx, si) {
            m |= window(prog, (&r, &v), l, who, &fcx, (si, Some(base)));
        }
    }
    m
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
    for z in yard::zones(l.part(), seat, r.n) {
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
            if in_place(&r, who, &fcx, si)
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
pub(in crate::control) fn each_unordered<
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
    let zones = yard::zones(fcx.p, who.0, fcx.n);
    if !fcx.watched {
        let (prog, r, v) = (cx.env.derive.prog, cx.g.regions(), cx.d.view());
        for z in zones {
            let mine = fcx.mine && z == zone::battlefield(fcx.n);
            for &slot in zone::segment(r.order, r.zones, r.index, z) {
                let si = usize::from(slot);
                if !(mine && another_players(&v, who.0, si))
                    && in_place(&r, who, &fcx, si)
                    && passes(prog, (&r, &v), l, who, &fcx, si)
                    && !f(slot)
                {
                    return;
                }
            }
        }
        return;
    }
    for z in zones {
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
pub(in super::super) fn fit_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
#[inline(always)]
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
    if l.part().takes == Takes::Group {
        return group_ok(cx, l, who);
    }
    let mut k = 0u16;
    each_unordered(cx, l, who, |_| {
        k += 1;
        k < super::kw::picks(l)
    });
    k >= super::kw::picks(l)
}

/// [`one_ok`] for a leg that takes a group.
#[cold]
#[inline(never)]
fn group_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
) -> bool {
    let set = fit_set(cx, l, who);
    group(cx, l, (&set, &[0; SLOT_WORDS])) != [0; SLOT_WORDS]
}

/// Those of `set` that can be the next to pay the [`Takes::Group`] leg `l` beside the objects `taken`, so that
/// all of it can be paid (CR 118.3). Expects `chars` pulled.
pub(super) fn group<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    of: (&SlotSet, &SlotSet),
) -> SlotSet {
    let v = cx.d.view();
    rule::completes(cx.g, &v, (l.part(), l.n.into()), of)
}

/// Those of `fits`, which can pay the leg `l` of `seat` out of a single graveyard, whoever's, that are in the
/// graveyard of `seat`; `None` where another one has enough (CR 118.3, 404.2). Expects `chars` pulled.
pub(in crate::control) fn own_yard<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    seat: u8,
    fits: &SlotSet,
) -> Option<SlotSet> {
    let (mine, mut own) = (zone::graveyard(usize::from(seat)), *fits);
    let mut others = *fits;
    for si in members(fits, 0) {
        let there = (cx.g.regions().slots.get(si)).is_some_and(|s| s.zone == mine);
        let out = if there { &mut others } else { &mut own };
        if let Some(w) = out.get_mut(si / 32) {
            *w &= !(1 << (si % 32));
        }
    }
    (group(cx, l, (&others, &[0; SLOT_WORDS])) == [0; SLOT_WORDS]).then_some(own)
}

/// Parts of one cost that take different objects (CR 118.3): what fits each, and how many it takes.
#[derive(Clone, Copy)]
pub(in crate::control) struct Apart {
    sets: [SlotSet; POOL_LEGS],
    need: [u32; POOL_LEGS],
    n: usize,
}

impl Apart {
    pub(in crate::control) const NONE: Self = Self {
        sets: [[0; SLOT_WORDS]; POOL_LEGS],
        need: [0; POOL_LEGS],
        n: 0,
    };

    /// Adds a part that takes `need` of `set`; `false` where there is no room for one more.
    pub(in crate::control) fn add(&mut self, set: SlotSet, need: u16) -> bool {
        let (Some(s), Some(n)) = (self.sets.get_mut(self.n), self.need.get_mut(self.n)) else {
            return false;
        };
        (*s, *n) = (set, need.into());
        self.n += 1;
        true
    }

    /// These once the first of them has taken the object in `slot`.
    pub(in crate::control) fn taken(mut self, slot: usize) -> Self {
        for w in self.sets.iter_mut().filter_map(|s| s.get_mut(slot / 32)) {
            *w &= !(1 << (slot % 32));
        }
        self.need[0] = self.need[0].saturating_sub(1);
        self
    }

    /// Whether there is room for one more.
    pub(in crate::control) fn room(&self) -> bool {
        self.n < POOL_LEGS
    }

    /// Part `to` has `n` of its objects.
    pub(in crate::control) fn has(&mut self, to: usize, n: u32) {
        if let Some(w) = self.need.get_mut(to) {
            *w = w.saturating_sub(n);
        }
    }

    /// [`Self::met`] where what the first part takes of `set` is there for part `to` after that (CR 601.2h): so
    /// many of the two are then one part, as few as pay. Needs [`Self::room`].
    pub(in crate::control) fn met_by(&self, (to, set): (usize, SlotSet)) -> bool {
        let need = |i: usize| self.need.get(i).copied().unwrap_or(0);
        (0..=need(0).min(need(to))).any(|n| {
            let mut all = *self;
            all.has(0, n);
            all.has(to, n);
            (n == 0 || all.add(set, n as u16)) && all.met()
        })
    }

    /// Of `legs`, for `who`; `None` for more of them than [`POOL_LEGS`] (no compiled card has more).
    pub(super) fn of<'l, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        who: Who,
        mut legs: impl Iterator<Item = &'l Leg>,
    ) -> Option<Self> {
        let mut all = Self::NONE;
        legs.all(|l| {
            let set = fit_set(cx, l, who);
            all.add(set, super::kw::picks(l))
        })
        .then_some(all)
    }

    /// Whether every part finds its objects, by Hall's condition: for every subset of the parts, the objects that
    /// fit at least one of them are as many as they take together. Exact.
    pub(in crate::control) fn met(&self) -> bool {
        (1usize..1 << self.n).all(|sub| size(&self.union(sub)) >= self.want(sub))
    }

    /// Whether the objects of `picked` can each pay a part of its own: for every subset of the parts, those that
    /// fit no other part are no more than it takes. Where [`Self::met`] held, more can then be picked until every
    /// part is paid.
    pub(super) fn holds(&self, picked: &SlotSet) -> bool {
        let every = (1usize << self.n) - 1;
        (1..=every).all(|sub| {
            let (mut only, others) = (*picked, self.union(every & !sub));
            only.iter_mut().zip(others).for_each(|(o, w)| *o &= !w);
            size(&only) <= self.want(sub)
        })
    }

    /// The objects that some part may take.
    pub(super) fn all(&self) -> SlotSet {
        self.union((1 << self.n) - 1)
    }

    /// How many objects the parts take together.
    pub(super) fn count(&self) -> u32 {
        self.want((1 << self.n) - 1)
    }

    /// The objects that some part of `sub` may take.
    fn union(&self, sub: usize) -> SlotSet {
        let mut u = [0u32; SLOT_WORDS];
        for (i, s) in self.sets.iter().enumerate() {
            if sub >> i & 1 != 0 {
                u.iter_mut().zip(s).for_each(|(u, &w)| *u |= w);
            }
        }
        u
    }

    /// How many objects the parts of `sub` take.
    fn want(&self, sub: usize) -> u32 {
        let of = |(i, _): &(usize, &u32)| sub >> i & 1 != 0;
        self.need.iter().enumerate().filter(of).map(|x| x.1).sum()
    }
}

/// How many slots `set` has.
fn size(set: &SlotSet) -> u32 {
    set.iter().map(|w| w.count_ones()).sum()
}

/// Whether the chosen legs of one pool find different objects (CR 602.2b, 118.3); false with more of them than
/// [`POOL_LEGS`] (no compiled card has more).
#[inline(never)]
pub(super) fn pool_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: Who,
    legs: &[Leg],
    from: u8,
) -> bool {
    let of = |l: &&Leg| l.part().chosen() && l.part().from == from && l.part().to != To::Forage;
    Apart::of(cx, who, legs.iter().filter(of)).is_some_and(|a| a.met())
}
