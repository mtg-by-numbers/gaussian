//! `gx-core::control::cast::costs`: stage `COSTS`, the life of symbols announced
//! as life (CR 107.4f), the alternative cost's non-mana parts (CR 601.2b,
//! 601.2h), the part of a paid kicker (CR 702.33a, 118.3, `kick::leg`) and a
//! spliced card's leg (`splice_legs`).
//!
//! A [`gx_prog::casting::flag::ALTERNATIVE`] record whose `alt` is a
//! [`leg::TAP_UNTAPPED`] leg taps `n` untapped permanents its caster controls
//! that pass the leg's filter: one `Choose` per pick, each answered by emitting
//! `Tap` at once inside the cast's undo mark, as `cast::convoke` pays its taps
//! (CR 601.2h: every part is paid in the order chosen, D4). Fewer candidates
//! than picks owed abandons the cast (CR 118.6): the undo mark rolls it back.
//! A kicked record's [`leg::SACRIFICE`] leg is paid the same way.
//!
//! Cost: `PAY` routes a cast here only when it owes such a part (`after_pay`);
//! every other cast never enters. The permanents a tap part needs are kept out
//! of the mana window before it (`tap_leg`).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use core::mem::offset_of;

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::part::{Does, Part, Takes, from};
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::activate::SLOT_WORDS;
use super::super::activate::costs::{self, event, power};
use super::super::combat::SlotSet;
use super::super::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError};
use super::{ADDL_AT, CURSOR, FLAGS, SEAT, abandon, ask, flag, obj, stage};
use crate::act::Acted;
use crate::legal::{Sink, arg_of, class, class_of, code};

/// Pre-approved additive reserve byte in `CastFrame` (D-ARCH1 rule 6): `0` =
/// none; `slot + 1` = a tap awaiting a suspended `EventKind::Tap` replacement.
/// The mana window's convoke taps (bit 0) and stuck answer (bit 7) share the
/// byte in a later stage; this stage reads it whole, and it is clear here.
const PENDING: usize = offset_of!(CastFrame, reserve);

/// A candidate's code operand: slot `i` is `i + 16`, as targets are.
const SLOT_BASE: u32 = crate::legal::operand::OBJECT_BASE;

/// Whether `kind` is a non-mana leg an alternative cost pays at stage `COSTS`
/// (CR 118.3, 118.9, 601.2b, 601.2h).
const fn alt_leg_kind(kind: u8) -> bool {
    matches!(
        kind,
        leg::TAP_UNTAPPED
            | leg::SACRIFICE
            | leg::DISCARD
            | leg::LIFE
            | leg::MOVE
            | leg::MOVE_EXILE
            | spell_legs::EXILE_FROM_HAND
            | spell_legs::EXILE_FROM_GRAVEYARD
            | spell_legs::RETURN_FROM_GRAVEYARD
            | spell_legs::REVEAL_HAND
    )
}

/// The alternative cost's non-mana leg of the spell in `slot`, if any.
fn alt_leg<G: gx_state::event::EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
) -> Option<Leg> {
    let (card, face) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))?;
    let rec = prog.casting(card, face).iter().find(|c| c.alternative())?;
    alt_leg_kind(rec.alt.kind).then_some(rec.alt)
}

/// The non-mana leg of the flashback permission the spell in `slot` was cast
/// with (CR 702.34a, 118.3, 601.2h); `None` for any other cast or a flashback
/// of mana only.
fn flashback_leg<G: gx_state::event::EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
) -> Option<Leg> {
    let (card, face, as_) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face, s.cast_as))?;
    if as_ != super::origin::FLASHBACK || gx_state::mutant::on("flashback-life-not-paid") {
        return None;
    }
    let rec = prog.casting(card, face).iter().find(|c| c.flashback())?;
    alt_leg_kind(rec.alt.kind).then_some(rec.alt)
}

/// The leg this cast pays at stage `COSTS`: the alternative cost's non-mana
/// part when the frame took the alternative (CR 601.2b, 118.9), else the
/// sacrifice of a kicker the caster paid (CR 702.33a, 118.3) or a required
/// additional cost / retrace discard leg.
pub(in crate::control) fn cost_leg<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Option<Leg> {
    let legs = own_legs(cx, f, o);
    super::splice_legs::current(cx, f, o, legs)
}

/// The parts of the cost of the cast in frame `f` that are no mana, without those of cards spliced onto it:
/// the one its face, its kicker or its alternative cost asks for, and beside it the card discarded for
/// retrace or jump-start (CR 118.8, 702.81a, 702.133a). One part is the first of the two.
pub(in crate::control) fn own_legs<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> (Option<Leg>, Option<Leg>) {
    let prog = cx.env.derive.prog;
    let addl = cx.read(f.at as usize + ADDL_AT, 2) as u16;
    // CR 601.2b, 601.2h, 118.8: else a required cost.
    let main = if cx.read(f.at as usize + FLAGS, 1) as u8 & flag::ALT == 0 {
        super::kick::leg(cx.g, prog, o.slot, addl)
            .or_else(|| flashback_leg(cx.g, prog, o.slot))
            .or_else(|| super::required_cost::of_slot(cx.g, prog, o.slot, addl))
            .map(|l| super::x_leg::resolve(cx, f, l))
            .or_else(|| super::origin::escape::leg(cx.g, prog, o.slot))
    } else {
        alt_leg(cx.g, prog, o.slot)
    };
    let way = way_leg(cx, f, o);
    match main {
        // Engine point (CR 118.8, 601.2h): wrong, the cast pays one part that is no mana.
        Some(_) if gx_state::mutant::on("way-to-cast-asks-for-one-part") => (main, None),
        Some(_) => (main, way),
        None => (way, None),
    }
}

/// What retrace, jump-start or an escape its card was given asks for beside the cost of the cast in frame `f` (CR
/// 702.81a, 702.133a, 702.138a).
pub(super) fn way_leg<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Option<Leg> {
    super::origin::retrace::leg(cx, f.at as usize)
        .or_else(|| super::origin::jumpstart::leg(cx.g, o.slot))
        .or_else(|| super::price::how(cx, f.at.into())?.leg())
}

/// Whether what the part `l` takes leaves the payer's hand.
pub(super) fn from_hand(l: &Leg) -> bool {
    let p = l.part();
    p.does == Does::Give && p.draws(gx_prog::part::from::HAND)
}

/// Whether [`own_legs`] pays its first part before the other: a part of the hand that fewer cards can
/// pay goes first, so the wider one does not take the card it needs (CR 601.2h).
pub(super) fn own_first(main: Option<&Leg>, beside: &Leg) -> bool {
    // What the other part puts into the graveyard can be exiled for escape (CR 601.2h).
    if beside.part().draws(gx_prog::part::from::YARD) {
        return !gx_state::mutant::on("given-escape-exiles-first");
    }
    // Engine point (CR 601.2h): wrong, a card is discarded before the one that is exiled for its colour.
    let kept =
        |l: &Leg| l.kind == leg::DISCARD || !gx_state::mutant::on("wide-discard-before-exile");
    main.is_some_and(|l| {
        from_hand(l) && l.part().picked() && l.filter != pf::Filter::ANY && kept(l)
    })
        // Engine point (CR 601.2h): wrong, the wide part takes the land the other one asks for.
        || gx_state::mutant::on("wide-discard-paid-first")
}

/// Whether `is` holds of every part of the cost of the cast in frame `f` that is paid after its mana: its
/// own, and those of the cards spliced onto it (CR 601.2h, 702.47a).
pub(in crate::control) fn each_leg<
    'a,
    'e,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'a, 'e, J, L, G, C>,
    f: FrameRef,
    mut is: impl FnMut(&mut Ctx<'a, 'e, J, L, G, C>, &Leg) -> Result<bool, StepError>,
) -> Result<bool, StepError> {
    let (o, prog) = (obj(cx, f), cx.env.derive.prog);
    let legs = own_legs(cx, f, o);
    for l in [legs.0, legs.1].into_iter().flatten() {
        if !is(cx, &l)? {
            return Ok(false);
        }
    }
    for i in 0..super::super::resolve::splice::count(cx.g, o) {
        if let Some(l) = super::splice_legs::leg_of(cx.g, prog, o, i)
            && !is(cx, &l)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `seat` can pay the part `l` of the cost of the cast in frame `f` as the board is (CR 118.3).
pub(in crate::control) fn payable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    l: &Leg,
) -> Result<bool, StepError> {
    let o = obj(cx, f);
    super::required_cost::leg_payable(cx, o, seat, l)
}

/// The life the cast in frame `f` still pays after its mana (CR 119.4, 601.2h): its
/// symbols announced as life, its own cost part and those of the cards spliced onto it.
/// 0 for a frame that is no cast at its mana stage.
#[inline]
pub(in crate::control) fn owed_life<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u32 {
    if f.kind != FrameKind::Cast || f.pc != stage::MANA {
        return 0;
    }
    let symbols = if cx.env.flex_pips {
        u32::from(super::flex::owed_life(cx, f))
    } else {
        0
    };
    let life = symbols.saturating_add(if cx.env.has_casting {
        leg_life(cx, f)
    } else {
        0
    });
    // Engine point (CR 119.4, 601.2h): wrong, a mana ability may take any life there is.
    if life != 0 && gx_state::mutant::on("cast-life-not-kept") {
        return 0;
    }
    life
}

/// The life parts of [`owed_life`] that are cost legs. Only a face with one in its
/// casting records, or a spell with a card spliced onto it, looks further.
fn leg_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u32 {
    let (o, prog) = (super::obj(cx, f), cx.env.derive.prog);
    let Some((card, face)) = (cx.g.regions().slots)
        .get(usize::from(o.slot))
        .map(|s| (s.card, s.face))
    else {
        return 0;
    };
    let life = |l: Option<Leg>| l.map_or(0, |l| u32::from(l.kind == leg::LIFE) * u32::from(l.n));
    let own = (prog.casting(card, face).iter())
        .any(|c| matches!(c.alt.kind, leg::LIFE | spell_legs::LIFE_X));
    let mut n = if own { life(cost_leg(cx, f, o)) } else { 0 };
    for i in 0..super::super::resolve::splice::count(cx.g, o) {
        n = n.saturating_add(life(super::splice_legs::leg_of(cx.g, prog, o, i)));
    }
    n
}

/// The permanent in `si` as a candidate for leg `l` (CR 602.2b, 601.2h): on
/// the battlefield, untapped (a tap leg only), not phased out, controlled by
/// `seat`, passing the leg's filter, and with `check` ([`watched`]) not one
/// whose tap, discard, sacrifice or exile can't happen (CR 101.2, 614.17b).
/// Expects `Chars` pulled, and `ReplIndex` for a tap leg.
fn fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
    si: usize,
    check: bool,
) -> Option<ObjRef> {
    let p = l.part();
    if !p.picked() {
        return None;
    }
    let (z, st, inc, n, there) = {
        let r = cx.g.regions();
        let s = r.slots.get(si)?;
        let there = costs::takes_from(p, s, seat, r.n);
        (s.zone, s.status, s.incarnation, r.n, there)
    };
    // CR 701.9a, 118.3, 400.3, 406.2, 701.4a: a permanent, or a card of the caster's hand or
    // graveyard, as the part's entry says; never the spell itself, which left there for the stack
    // (CR 601.2a).
    let non_bf = z != zone::battlefield(n);
    // Wrong engines (points `behold-counts-itself`, `escape-counts-itself`): the
    // spell itself is a candidate for a behold leg, or for escape's exile leg.
    let itself = si == usize::from(o.slot)
        && !(beholds(p) && gx_state::mutant::on("behold-counts-itself"))
        && !(p.from == from::YARD && gx_state::mutant::on("escape-counts-itself"));
    if !there
        || (non_bf && itself)
        || st & status::PHASED_OUT != 0
        || (p.taps() && st & status::TAPPED != 0)
    {
        return None;
    }
    if check && cant_happen(cx, l, (si, non_bf), seat) {
        return None;
    }
    let obj = ObjRef {
        slot: si as u16,
        incarnation: inc,
    };
    let v = cx.d.view();
    let e = chars::get(&v, si)?;
    // A card in a hand or graveyard has its owner's seat, not a controller.
    if !non_bf && e.controller() != seat {
        return None;
    }
    // CR 701.61a: a graveyard card of a forage is any card; the filter is the Food's.
    if non_bf && l.kind == spell_legs::FORAGE {
        return Some(obj);
    }
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let mut cand = chars::candidate(prog, &e, obj.to_u32(), &l.filter, r.slots.get(si));
    crate::facts::fill_turn_history(&mut cand, &l.filter, &r, si);
    // CR 122.1, 700.9: its counters, and what else makes it modified.
    if l.filter.reads_counters() {
        let store = (&*r.slots, &*r.counter_spill);
        chars::fill_counters(&mut cand, &l.filter, store.1, store.0.get(si));
        chars::fill_worn(&mut cand, &l.filter, (&v, prog), store, (si, seat));
    }
    let mut fx = FilterCx {
        controller: seat,
        source: o.to_u32(),
        protector: crate::chosen::protector_cx(cx.g, &l.filter, o.to_u32()),
        x: super::cost_x::read(cx, &l.filter),
        ..FilterCx::default()
    };
    crate::chosen::fill_resolving(cx.g, &l.filter, &mut fx, 0);
    // CR 508.1b, 509.1h: whom it attacks and who blocks it.
    let r = cx.g.regions();
    cand.defender = crate::control::combat::defender_code(&r, &v, si, seat, &l.filter);
    cand.blocked_by = crate::control::combat::blocked_by_bits(&r, &l.filter, obj.to_u32(), &fx, 0);
    pf::test(&l.filter, &cand, &fx).then_some(obj)
}

/// Whether part `p` shows a card of the hand or beholds, to stay or to be exiled: what the wrong engines of
/// CR 701.4a and 701.20a break.
const fn beholds(p: Part) -> bool {
    matches!(p.does, Does::Show) || p.from == from::FIELD | from::HAND
}

/// Whether what leg `l` does with the object in `si`, which `off` says is a card in a hand or graveyard, can't happen
/// (CR 101.2, 614.17b).
fn cant_happen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    (si, off): (usize, bool),
    seat: u8,
) -> bool {
    // A forage gives a graveyard card to exile, a Food to sacrifice (CR 701.61a).
    let gives = match l.kind {
        _ if l.part().taps() => return super::convoke::tap_prohibited(cx, si as u16),
        spell_legs::FORAGE if off => spell_legs::EXILE_FROM_GRAVEYARD,
        spell_legs::FORAGE => leg::SACRIFICE,
        k => k,
    };
    costs::cant_give(cx, (gives, l.n), si, (seat, costs::Whose::Own))
}

/// Whether some replacement watches the event that pays leg `l`, so that
/// [`fits`] has to ask whether it can happen (CR 614.17b).
fn watched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
) -> Result<bool, StepError> {
    match l.kind {
        _ if l.part().taps() => super::convoke::pull_tap_repl(cx),
        spell_legs::FORAGE => Ok(costs::gives_watched(cx, leg::SACRIFICE)),
        k => Ok(costs::gives_watched(cx, k)),
    }
}

/// Calls `f` with each candidate slot for leg `l`, ascending, until it
/// returns false. Pulls `Chars` once and `ReplIndex` once.
pub(in crate::control) fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
    mut f: impl FnMut(ObjRef) -> bool,
) -> Result<(), StepError> {
    // CR 701.9b, 118.3: the cards a random part may take are those a choice of the same cards has.
    let l = &match l.part().takes {
        Takes::Random => Leg {
            kind: l.part().plain,
            ..*l
        },
        _ => *l,
    };
    let p = l.part();
    if !p.picked() {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let check = watched(cx, l)?;
    let mut walk = super::SlotWalk::empty();
    let r = cx.g.regions();
    let hand = zone::hand(usize::from(seat));
    for z in costs::zones(p, seat, r.n) {
        // Wrong engine (CR 701.4a): a behold leg reads no hand.
        if z == hand && beholds(p) && gx_state::mutant::on("cast-behold-no-hand") {
            continue;
        }
        for &si in zone::segment(r.order, r.zones, r.index, z) {
            walk.insert(si);
        }
    }
    while let Some(si) = walk.pop() {
        if let Some(obj) = fits(cx, o, seat, l, usize::from(si), check)
            && !f(obj)
        {
            return Ok(());
        }
    }
    Ok(())
}

/// Stage `COSTS` (CR 601.2b, 601.2h): pay the cast's non-mana leg, or move
/// on to `COMMIT`. Abandons the cast when the leg cannot be paid (CR 118.6).
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
) -> Result<Flow, StepError> {
    // CR 107.4f: the symbols announced as life, one payment.
    let symbols = super::flex::take_owed(cx, f)?;
    if symbols != 0 {
        return pay_life(cx, f, o, (seat, symbols));
    }
    let Some(l) = cost_leg(cx, f, o) else {
        return cx.set_pc(f.at, stage::COMMIT).map(|()| Flow::Continue);
    };
    let next = if taps_first(&l) {
        stage::MANA
    } else {
        stage::COMMIT
    };
    if l.kind == leg::LIFE {
        part_paid(cx, f, o, next)?;
        return pay_life(cx, f, o, (seat, l.n));
    }
    if l.kind == spell_legs::REVEAL_HAND {
        return super::behold_leg::reveal_hand(cx, f, seat, next);
    }
    // CR 701.67a: what was tapped to help paid the mana.
    if l.part().does == Does::Nothing {
        return part_paid(cx, f, o, next);
    }
    let picked = cx.read(f.at as usize + CURSOR, 1) as u16;
    let owes = super::blight_leg::owed(&l);
    if picked >= owes {
        return part_paid(cx, f, o, next);
    }
    if spell_legs::taps_power(l.kind) {
        return by_power(cx, f, (o, seat), &l);
    }
    let l = super::forage_leg::narrow(l, picked);
    if !enough(cx, (o, seat), &l, owes - picked)? {
        return abandon(cx, f);
    }
    // CR 701.9b: nobody picks the card.
    if l.part().takes == Takes::Random && !gx_state::mutant::on("cast-random-discard-asks") {
        return match super::several::at_random(cx, f, (o, seat), &l)? {
            true => Ok(Flow::Continue),
            false => abandon(cx, f),
        };
    }
    // CR 603.2c, 603.10a: the objects of one part are picked first and move together.
    if picked == 0 && super::several::open(cx, f, (o, seat), &l)? {
        return Ok(Flow::Continue);
    }
    Ok(ask(seat))
}

/// Opens the list for a part that taps any number of creatures with enough power together (CR 702.194a). It
/// pays the whole part, which is counted here, or the cast is taken back.
fn by_power<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    l: &Leg,
) -> Result<Flow, StepError> {
    let fits = fitting(cx, (o, seat), l)?;
    if power::reach(cx, &fits, (o.slot, l.kind)) < i64::from(l.n) {
        return abandon(cx, f);
    }
    power::open_list(cx, (f, seat), l, &fits)?;
    cx.set(f.at as usize + CURSOR, 1, l.n.min(255).into())
        .map(|()| Flow::Continue)
}

/// Pays `n` life for the cast in frame `f` (CR 119.4, 601.2h), which has moved on already, or takes the cast
/// back where that cannot be done.
fn pay_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    (seat, n): (u8, u16),
) -> Result<Flow, StepError> {
    if costs::life::pay(cx, f, (seat, n), o)? {
        Ok(Flow::Continue)
    } else {
        abandon(cx, f)
    }
}

/// Moves the cast in frame `f` on from a paid part of its cost: to the next part of a card spliced onto it, or
/// to stage `next`.
fn part_paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    next: u16,
) -> Result<Flow, StepError> {
    if super::splice_legs::is_part(cx, f) {
        let beside = own_legs(cx, f, o).1.is_some();
        return super::splice_legs::advance(cx, f, o, beside);
    }
    cx.set_pc(f.at, next).map(|()| Flow::Continue)
}

/// Candidates of a tap leg past which no set of them is searched.
pub(in crate::control) const GUARD_MAX: usize = 32;

/// Most permanents a tap leg takes that the mana test follows; a leg that taps
/// more is tested one pick at a time.
pub(in crate::control) const TAP_SET_MAX: usize = 4;

/// Whether some set of `k` of `slots`, besides `fixed` when given (itself left
/// out of the choice), makes `pays` hold for the whole set (CR 601.2g, 601.2h):
/// the permanents a cost taps are tapped together, so each test is of the set,
/// not of one tap. The first set that pays ends the search. `k` plus the
/// `fixed` slot is at most [`TAP_SET_MAX`].
pub(in crate::control) fn some_set<E>(
    slots: &[u16],
    fixed: Option<u16>,
    k: usize,
    pays: &mut impl FnMut([Option<u16>; TAP_SET_MAX]) -> Result<bool, E>,
) -> Result<bool, E> {
    let mut rest = [0u16; GUARD_MAX];
    let mut m = 0usize;
    for &s in slots.iter().filter(|&&s| Some(s) != fixed) {
        if let Some(x) = rest.get_mut(m) {
            *x = s;
            m += 1;
        }
    }
    if k > m || k + usize::from(fixed.is_some()) > TAP_SET_MAX {
        return Ok(false);
    }
    // `idx` holds the chosen positions of `rest`, ascending: each combination
    // of `k` of the `m` is tried once, in order.
    let mut idx = [0usize; TAP_SET_MAX];
    for (t, x) in idx.iter_mut().enumerate() {
        *x = t;
    }
    loop {
        let mut skip = [None; TAP_SET_MAX];
        let from = usize::from(fixed.is_some());
        for (t, out) in skip.iter_mut().enumerate() {
            *out = if t < from {
                fixed
            } else if t - from < k {
                idx.get(t - from).and_then(|&i| rest.get(i)).copied()
            } else {
                None
            };
        }
        if pays(skip)? {
            return Ok(true);
        }
        let Some(t) = (0..k)
            .rev()
            .find(|&t| idx.get(t).is_some_and(|&x| x + k < m + t))
        else {
            return Ok(false);
        };
        let from = idx.get(t).copied().unwrap_or(0) + 1;
        for (x, v) in idx.iter_mut().skip(t).take(k - t).zip(from..) {
            *x = v;
        }
    }
}

/// Stage `COSTS`'s list: one `CHOOSE` per candidate for the next pick
/// (CR 601.2b, 601.2h). The mana is paid by now, so any candidate will do.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let o = obj(cx, f);
    let Some(l) = cost_leg(cx, f, o) else {
        return Ok(());
    };
    if !l.part().picked() {
        return Ok(());
    }
    let picked = cx.read(f.at as usize + CURSOR, 1) as u16;
    if picked >= super::blight_leg::owed(&l) {
        return Ok(());
    }
    let l = super::forage_leg::offer(cx, (o, seat), l, picked)?;
    each(cx, o, seat, &l, |obj| {
        sink.push(code(class::CHOOSE, u32::from(obj.slot) + SLOT_BASE))
    })
}

/// Stage `COSTS`'s answer: validate the pick, emit its `Tap` at once inside
/// the cast's undo mark (CR 601.2h), and count it (CR 118.11: a replaced cost
/// action still pays). A tap whose replacement suspends is counted when the
/// `Replace` frame finishes ([`resumed`]).
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let o = obj(cx, f);
    let Some(l) = cost_leg(cx, f, o) else {
        return Err(StepError::OutOfRange);
    };
    if !l.part().picked() {
        return Err(StepError::OutOfRange);
    }
    let picked = cx.read(f.at as usize + CURSOR, 1) as u16;
    if picked >= super::blight_leg::owed(&l) {
        return Err(StepError::OutOfRange);
    }
    let full = l;
    let l = super::forage_leg::offer(cx, (o, seat), l, picked)?;
    let si = arg_of(action)
        .checked_sub(SLOT_BASE)
        .and_then(|s| u16::try_from(s).ok())
        .ok_or(StepError::OutOfRange)?;
    cx.pull(ViewId::Chars)?;
    let check = watched(cx, &l)?;
    let obj = fits(cx, o, seat, &l, usize::from(si), check).ok_or(StepError::OutOfRange)?;
    let (si, obj) = super::required_cost::first_instead(cx, o, seat, &l, (si, obj))?;
    let ev = match event::paying(cx, (l.kind, l.n), obj, super::several::by(o, seat)) {
        Some(ev) if l.part().does != Does::Show => ev,
        // CR 701.4a: what is shown stays where it is. CR 608.2h: the spell reads it as it was shown.
        shown => {
            // Engine point (CR 608.2h): wrong, the spell knows nothing of the card.
            if !gx_state::mutant::on("shown-card-unread") {
                super::paid_cost::record(cx, o, seat, &l, usize::from(si))?;
            }
            return super::behold_leg::behold(cx, f, shown);
        }
    };
    cx.set(f.at as usize + PENDING, 1, u64::from(si) + 1)?;
    let food = super::forage_leg::is_food(cx, &full, obj);
    super::paid_cost::record(cx, o, seat, &l, usize::from(si))?;
    super::origin::rider::returned(cx, o, usize::from(si))?;
    // CR 701.61a: the Food alone is the whole forage.
    let did = match food {
        true => costs::evidence::deed(cx, (full.kind, seat)),
        false => None,
    };
    let acted = super::super::step::act_cost(cx, ev, did)
        .map_err(|e| super::super::replace::step_error(e, f))?;
    match acted {
        Acted::Done { .. } => {
            super::cost_link::write(cx, o, usize::from(si))?;
            paid(cx, f, acted)?;
            super::forage_leg::ends(cx, f, &full, food)
        }
        Acted::Suspended { .. } => Ok(()),
    }
}

/// Finishes a suspended tap after its `Replace` frame pops (CR 118.11,
/// 614.1): clears the pending slot and counts the pick when the tap happened
/// or a replacement dropped it, exactly as [`answer`] decides for a tap
/// dropped without a choice.
pub(crate) fn resumed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    acted: Acted,
) -> Result<(), StepError> {
    if cx.read(f.at as usize + PENDING, 1) == 0 {
        return Ok(());
    }
    let o = obj(cx, f);
    if matches!(acted, Acted::Done { .. }) {
        let slot = cx.read(f.at as usize + PENDING, 1) as usize - 1;
        super::cost_link::write(cx, o, slot)?;
    }
    paid(cx, f, acted)
}

/// Clears the pending byte and counts the pick when the tap happened or a
/// replacement dropped it (CR 118.11).
fn paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    acted: Acted,
) -> Result<(), StepError> {
    cx.set(f.at as usize + PENDING, 1, 0)?;
    if let Acted::Done {
        emitted, result, ..
    } = acted
        && (emitted > 0 || result & crate::replace::result::SKIPPED != 0)
    {
        let picked = cx.read(f.at as usize + CURSOR, 1);
        return cx.set(f.at as usize + CURSOR, 1, picked.saturating_add(1));
    }
    Ok(())
}

/// Every object that fits part `l` of the cost of `o`, as a set ([`each`]).
pub(super) fn fitting<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, seat): (ObjRef, u8),
    l: &Leg,
) -> Result<SlotSet, StepError> {
    let mut fits: SlotSet = [0; SLOT_WORDS];
    each(cx, o, seat, l, |c| {
        if let Some(w) = fits.get_mut(usize::from(c.slot) / 32) {
            *w |= 1 << (c.slot % 32);
        }
        true
    })?;
    Ok(fits)
}

/// Whether what fits part `l` of the cost of `o` pays the `owes` that are left of it (CR 118.3): so many
/// objects, or cards with so much mana value together (CR 701.59b).
pub(super) fn enough<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, seat): (ObjRef, u8),
    l: &Leg,
    owes: u16,
) -> Result<bool, StepError> {
    if costs::several::by_total(l) {
        let set = fitting(cx, (o, seat), l)?;
        return Ok(costs::evidence::enough(cx, &set, l));
    }
    Ok(count(cx, o, seat, l)? >= owes)
}

/// How many permanents `seat` controls that may pay the sacrifice leg `l` for
/// the spell `o` (CR 702.33a, 118.3): the spell is on the stack, so it is
/// never one of them. Pulls `Chars`.
pub(super) fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
) -> Result<u16, StepError> {
    if l.kind == spell_legs::FORAGE {
        return super::forage_leg::count(cx, o, seat, l);
    }
    let mut have = 0u16;
    each(cx, o, seat, l, |_| {
        have = have.saturating_add(1);
        have < super::blight_leg::owed(l)
    })?;
    Ok(have)
}

/// The wrong engine (scoped point `TapCostBeforeMana`): a tap leg is paid
/// before the mana window (CR 601.2g).
#[inline]
pub(super) fn tap_before_mana() -> bool {
    gx_state::mutant::on("tap-cost-before-mana")
}

/// Whether leg `l` is one [`tap_before_mana`] pays first.
fn taps_first(l: &Leg) -> bool {
    tap_before_mana() && l.kind == leg::TAP_UNTAPPED
}

/// [`taps_first`] for the cast in frame `f`, from stage `TOTAL`: whether it
/// went to `COSTS`.
pub(super) fn first<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<bool, StepError> {
    if !cost_leg(cx, f, o).is_some_and(|l| taps_first(&l)) {
        return Ok(false);
    }
    cx.set(f.at as usize + CURSOR, 1, 0)?;
    cx.set_pc(f.at, stage::COSTS).map(|()| true)
}

/// After stage `PAY` (CR 601.2g, 601.2h): a cast whose cost has a part that
/// is no mana (a tap, a sacrifice, a discard) pays it now, at `COSTS`, its
/// picks counted from zero; every other cast commits. Mana abilities are
/// activated before costs are paid and the total is paid in any order, so
/// paying the mana first lets a land tapped for mana be the one sacrificed
/// (a cost that sacrificed it first could leave the mana unpayable and the
/// cast abandoned every time it is tried, a loop of the same decisions).
pub(super) fn after_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<Flow, StepError> {
    let alt = cx.read(f.at as usize + FLAGS, 1) as u8 & flag::ALT != 0;
    let addl = cx.read(f.at as usize + ADDL_AT, 2) as u16;
    let prog = cx.env.derive.prog;
    let (own, beside) = own_legs(cx, f, o);
    let beside = beside.is_some();
    let owed =
        if beside || super::flex::owed_life(cx, f) != 0 || super::splice_legs::any(cx.g, prog, o) {
            true
        } else if alt {
            cx.env.has_casting && own.is_some_and(|l| !taps_first(&l))
        } else {
            (addl != 0
                && super::kick::leg(cx.g, prog, o.slot, addl).is_some_and(|l| !taps_first(&l)))
                || (cx.env.has_casting
                    && (super::required_cost::of_slot(cx.g, prog, o.slot, addl)
                        .is_some_and(|l| !taps_first(&l))
                        || way_leg(cx, f, o).is_some()
                        || super::origin::escape::leg(cx.g, prog, o.slot).is_some()
                        || flashback_leg(cx.g, prog, o.slot).is_some_and(|l| !taps_first(&l))))
        };
    // The wrong engine (scoped point `CostLegSkippedAfterMana`) commits
    // without paying the leg.
    if owed && !gx_state::mutant::on("cost-leg-skipped-after-mana") {
        cx.set(f.at as usize + CURSOR, 1, 0)?;
        super::splice_legs::enter(cx, f, o, beside)?;
        return cx.set_pc(f.at, stage::COSTS).map(|()| Flow::Continue);
    }
    cx.set_pc(f.at, stage::COMMIT).map(|()| Flow::Continue)
}
