//! `gx-core::control::cast::origin::alt_cast`: a spell its caster can pay
//! only by its alternative cost (CR 601.2b, 118.9), one of its own or one that a
//! rule gives ([`super::ruled`]), and an alternative cost under a
//! battlefield-count condition (CR 118.9, 601.2f).
//!
//! **The listing** ([`alt_castable`]): after the printed cast's test
//! (`cast::castable::castable_card`) fails on a face with a
//! [`gx_prog::casting::flag::ALTERNATIVE`] record, the same test with the
//! record's cost in place of the mana cost ([`super::printed_testable`]):
//! timing, targets and the total under the battlefield's cost modifiers, the
//! spell's additional costs kept (CR 118.9d), the record's condition holding
//! ([`affinity::holds_there`]), and its tap leg payable. A tap leg is payable when
//! `n` of its candidates each leave the total payable once tapped (a permanent
//! tapped as a cost makes no mana, CR 601.2g, 601.2h), the guard stage
//! `COSTS` applies to each pick (`cast::costs`).
//!
//! **The question** ([`announce`]): the alternative-cost question is posed
//! only while the printed cost can be paid; when it cannot, the cast takes
//! the alternative with no question (05 "no dead end": a listed cast is never
//! led to a cost it cannot pay). Where a rule gives a cost too, [`ways`] says which
//! of all of them can be paid. **The condition** ([`offered`]): an
//! alternative cost whose record has a condition beside it is offered only
//! while that holds ("if there are thirteen or more creatures on the battlefield").
//!
//! Cost: a program with no casting record pays nothing (its listing never
//! reaches this test, `cast::castable`); a face with no alternative record
//! one record scan. The tap-leg guard computes the potential once per candidate, only
//! for a card whose mana cost cannot be paid.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::casting::{Casting, alt};
use gx_prog::spell::{Leg, Spell, Timing, leg};
use gx_state::event::EmitStore;
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::{
    FLAGS, Listing, SEAT, SlotWalk, UNCASTABLE, Way, affinity, ask, candidates, costmods, costs,
    flag, kick, required_cost, total, turn_bound,
};
use super::{alt_record, face_of, printed_testable_for, ruled};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, commander, stall};

/// The listing's alternative-cost test, out of line, asked by
/// `cast::castable` for a program with casting records once the printed
/// cast fails: the face's
/// `ALTERNATIVE` record, its condition, and the printed cast's other tests
/// with the record's cost (plus a commander's tax, CR 903.8) as the mana cost;
/// then the same with each cost that a rule gives. With `instant` its timing
/// doesn't matter (CR 608.2g). `own` and `given` say which of the two kinds to ask about.
#[inline(never)]
pub(in crate::control::cast) fn alt_castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, in_hand): (u16, bool),
    face: u8,
    memo: &mut Listing<MODS, FLEX>,
    (instant, own, given): (bool, bool, bool),
) -> Result<bool, StepError> {
    let command = !in_hand && commander::from_command(cx.g, seat, slot);
    if !in_hand && !command {
        return Ok(false);
    }
    let at = (seat, slot, card, face);
    let only = ruled::using(cx, slot);
    let prog = cx.env.derive.prog;
    if own
        && of_keyword(only, own_keyword(prog, card, face))
        && own_castable(cx, at, command, memo, instant)?
    {
        return Ok(true);
    }
    // Engine point (CR 118.9): wrong, a spell that only such a cost pays for is not listed.
    if !given || gx_state::mutant::on("given-cost-not-listed") {
        return Ok(false);
    }
    let mut n = 0;
    while let Some((way, _)) = ruled::nth(cx, (seat, None), (slot, card, face), n)? {
        n += 1;
        let Some(rec) = ruled::cost(cx.env.derive.prog, way, (card, face)) else {
            continue;
        };
        let keyword = rec.given_keyword();
        let instant = instant || timed(cx.g, seat, keyword).is_some();
        if of_keyword(only, keyword)
            && at_cost(cx, at, (&rec, Way::Given(way, n)), command, memo, instant)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// [`alt_castable`] for the alternative cost of the face's own.
#[inline(always)]
pub(super) fn own_castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    command: bool,
    memo: &mut Listing<MODS, FLEX>,
    instant: bool,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let alt = prog
        .casting(card, face)
        .iter()
        .find(|c| c.alternative())
        .copied();
    let Some(rec) = alt.filter(|_| !gx_state::mutant::on("alt-cost-not-listed")) else {
        return Ok(false);
    };
    let rider = if prog.has_alt_riders() {
        prog.alt_rider(card, face)
    } else {
        0
    };
    // CR 702.190a: some costs may be paid only in the caster's own declare blockers step.
    let time = timed(cx.g, seat, alt::of_rider(rider));
    if time == Some(false) {
        return Ok(false);
    }
    // CR 702.185a: a warp cost may be paid only from the caster's hand, or from the caster's
    // graveyard when the card's own ability allows casting it from there using its warp ability.
    if rider == gx_prog::casting::rider::WARP {
        let hand = gx_state::zone::hand(usize::from(seat));
        let yard = gx_state::zone::graveyard(usize::from(seat));
        let yard_ok = gx_view::chars::casting_active(prog, card, face).any(Casting::yard_alt);
        if !cx
            .g
            .regions()
            .slots
            .get(usize::from(slot))
            .is_some_and(|s| s.zone == hand || (yard_ok && s.zone == yard))
        {
            return Ok(false);
        }
    }
    if !allowed(cx, (seat, slot), (card, face), &rec)? {
        return Ok(false);
    }
    let way = (&rec, Way::Alternative);
    let instant = time.is_some() || instant;
    at_cost(cx, (seat, slot, card, face), way, command, memo, instant)
}

/// Whether the face can be cast now for the cost of `rec`, which the search knows as `way`, instead of its mana
/// cost.
pub(super) fn at_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    (rec, way): (&Casting, Way),
    command: bool,
    memo: &mut Listing<MODS, FLEX>,
    instant: bool,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(mut spell) = prog.spell(card, face) else {
        return Ok(false);
    };
    // CR 305.9, 601.3: an uncastable type or a turn bound refuses it
    // whatever cost is paid.
    if prog.face(card, face).types & UNCASTABLE != 0
        || !turn_bound::allows(cx, (seat, slot), (card, face))?
    {
        return Ok(false);
    }
    let tax = if command {
        commander::tax(cx.g, slot)
    } else {
        0
    };
    // CR 118.9: the alternative cost replaces the mana cost, including `{X}`.
    spell = rec.price(spell);
    spell.cost = total::with_generic(spell.cost, tax);
    // Engine point (CR 118.9d): wrong, only the mana cost has the permission's mana beside it.
    if memo.more != [0; 8] && !gx_state::mutant::on("permit-mana-beside-the-mana-cost-alone") {
        spell = required_cost::with_pips(&spell, &memo.more);
    }
    if instant {
        spell.timing = Timing::Instant;
    }
    memo.way = Some(way);
    let ok = pays(cx, seat, (slot, card, face), &spell, &rec.alt, memo);
    memo.way = None;
    ok
}

/// Whether the card can be cast now for the cost `at` that an effect names which has it cast as it resolves (CR 118.9):
/// the timing is not asked (CR 608.2g).
pub(super) fn resolving<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    id: (u8, u16, u16, u8),
    at: ruled::RecAt,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(rec) = ruled::cost(prog, at, (id.2, id.3)) else {
        return Ok(false);
    };
    let way = (&rec, Way::Given(at, 0));
    if prog.has_cost_mods() {
        at_cost(cx, id, way, false, &mut Listing::<true, true>::new(), true)
    } else {
        at_cost(cx, id, way, false, &mut Listing::<false, true>::new(), true)
    }
}

/// Whether `seat` may pay the cost of `keyword` in this step, for one with a time of its own ([`alt::in_blockers`]):
/// then the spell's own timing doesn't matter. `None` for a cost that is paid whenever the spell can be cast.
pub(super) fn timed<G: EmitStore + ?Sized>(g: &mut G, seat: u8, keyword: u8) -> Option<bool> {
    if !alt::in_blockers(keyword) {
        return None;
    }
    // Engine point (CR 702.190a): wrong, the cost is paid at any time.
    if gx_state::mutant::on("keyword-cost-any-time") {
        return Some(true);
    }
    let t = &g.regions().turn_plan;
    Some(t.active == seat && t.cursor == crate::control::step::id::BLOCKERS)
}

/// The keyword of the face's own alternative cost, for one with a rider; 0 for any other.
fn own_keyword(prog: &dyn Program, card: u16, face: u8) -> u8 {
    if prog.has_alt_riders() {
        alt::of_rider(prog.alt_rider(card, face))
    } else {
        0
    }
}

/// Whether a cost of `keyword` is one that a cast for a cost of `only` pays, 0 for any cost (CR 118.9b).
const fn of_keyword(only: u8, keyword: u8) -> bool {
    only == 0 || only == keyword
}

/// Whether a cost without a time of its own is a way to cast the spell `o` now (CR 307.5, 702.190a): a spell offered
/// for one that has its time may have no other time for the rest.
fn printed_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat, spell): (ObjRef, u8, &Spell<'_>),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some((card, face)) = face_of(cx.g, o).filter(|_| prog.has_alt_riders()) else {
        return Ok(true);
    };
    let mut keyword = own_keyword(prog, card, face);
    let mut n = 0;
    while timed(cx.g, seat, keyword) != Some(true) {
        let Some((at, _)) = given(cx, f, o, n) else {
            return Ok(true);
        };
        keyword = at.of(prog).map_or(0, Casting::given_keyword);
        n += 1;
    }
    Ok(spell.timing == Timing::Instant
        || prog.face(card, face).keywords & gx_view::chars::kw::FLASH != 0
        || super::super::flash::ok(cx, seat, (o.slot, card, face))?)
}

/// Whether `spell`, at the alternative cost with the other part `l`, can be cast and paid for.
fn pays<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    l: &Leg,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let id = (slot, card, face);
    // The targets are those of the printed text where the cost is none of the face's own (CR 601.2c).
    let own = !matches!(memo.way, Some(Way::Given(..)));
    // CR 118.3, 118.8, 118.9d: `printed_testable_for` enforces required additional
    // costs and prices the mana of a cost choice's way into `spell`.
    let paid = memo.with_leg(cx, (seat, slot, face), l, |cx, memo| {
        printed_testable_for(cx, seat, id, spell, memo, (false, own.into()))
    })?;
    if !paid {
        return Ok(false);
    }
    if l.kind == 0 || leg_payable::<_, _, _, _, MODS, FLEX>(cx, seat, id, spell, l, own)? {
        return Ok(!memo.denied(cx, (seat, slot, face)));
    }
    // A walk without what the leg taps leaves out its abilities with no `{T}`, and those that give up
    // another permanent for them (CR 601.2g).
    let tap = l.kind == leg::TAP_UNTAPPED && memo.contested();
    // Engine point (CR 118.9, 601.2g): wrong, such a cost takes the cards that are there before its mana.
    let now = gx_state::mutant::on("alternative-cost-takes-what-is-there");
    // CR 701.59b: nobody chooses to collect evidence that the graveyard does not hold as it is.
    let waits = !now && l.part().takes != gx_prog::part::Takes::Sum;
    let more = tap || waits && super::super::required_cost::refilled(cx, seat, l)?;
    Ok(more && memo.asks(cx, (seat, slot, face), None))
}

/// Whether a flashback cost's non-mana leg `l` can be paid beside `spell`'s
/// total (CR 702.34a, 601.2h, 118.3).
pub(super) fn flashback_leg<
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
    spell: &Spell<'_>,
    l: &Leg,
) -> Result<bool, StepError> {
    leg_payable::<_, _, _, _, MODS, FLEX>(cx, seat, (slot, card, 0), spell, l, false)
}

/// Whether a casting cost's non-mana leg `l` can be paid beside `spell`'s
/// total (CR 601.2b, 601.2h, 118.3): `n` candidates, and for a tap leg some
/// `n` of them that leave the total payable once tapped together.
pub(super) fn leg_payable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    l: &Leg,
    alt_paid: bool,
) -> Result<bool, StepError> {
    if alt_paid && l.filter.reads_x() {
        return candidates::feasible::x::alt_some(cx, spell, (slot, seat));
    }
    let incarnation =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.incarnation);
    let o = ObjRef { slot, incarnation };
    if l.kind != leg::TAP_UNTAPPED {
        return super::super::required_cost::leg_payable(cx, o, seat, l);
    }
    let mut walk = SlotWalk::empty();
    costs::each(cx, o, seat, l, |c| {
        walk.insert(c.slot);
        true
    })?;
    // The permanents are tapped together, so for a tap leg the test is of the
    // set (CR 601.2g, 601.2h): some `n` of them leave the total payable. The
    // wrong engine (scoped point `AltListingTapIgnoresMana`) counts the
    // candidates that leave it payable one at a time; so does a leg that taps
    // more than the search follows, or lists more than it holds.
    let n = usize::from(l.n);
    let mut cands = [0u16; costs::GUARD_MAX];
    let mut m = 0usize;
    let mut over = false;
    while let Some(c) = walk.pop() {
        match cands.get_mut(m) {
            Some(x) => *x = c,
            None => over = true,
        }
        m += 1;
    }
    if m < n {
        return Ok(false);
    }
    let ignore = gx_state::mutant::on("alt-listing-tap-ignores-mana");
    let set = !over && n <= costs::TAP_SET_MAX && !ignore;
    if set {
        let all = cands.get(..m).unwrap_or(&[]);
        return costs::some_set(all, None, n, &mut |skip| {
            keeps_mana::<_, _, _, _, MODS, FLEX>(
                cx,
                seat,
                (slot, card, face),
                spell,
                skip,
                alt_paid,
            )
        });
    }
    let mut have = 0u16;
    for &c in cands.iter().take(m) {
        if have >= l.n {
            break;
        }
        let keeps = ignore
            || keeps_mana::<_, _, _, _, MODS, FLEX>(
                cx,
                seat,
                (slot, card, face),
                spell,
                [Some(c), None, None, None],
                alt_paid,
            )?;
        have += u16::from(keeps);
    }
    Ok(have >= l.n)
}

/// Whether `spell`'s total stays payable from `seat`'s potential without the
/// permanents in `skip` (CR 601.2g, 601.2h), under the same tests as the
/// listing ([`printed_testable`]) over a listing memo of its own.
fn keeps_mana<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    skip: [Option<u16>; 4],
    alt_paid: bool,
) -> Result<bool, StepError> {
    let mut m = Listing::<MODS, FLEX>::new();
    let s = m
        .full
        .insert(crate::mana::Supply::of([0; gx_state::event::mana::CELLS]));
    crate::control::activate::try_potential_into_without(cx, seat, (skip, None), s)?;
    if MODS {
        let a = m.active.insert(costmods::Active::NONE);
        costmods::Active::collect(cx, seat, a)?;
    }
    printed_testable_for(
        cx,
        seat,
        (slot, card, face),
        spell,
        &mut m,
        (false, u8::from(alt_paid)),
    )
}

/// Whether the cast in frame `f` takes the card `o` from its caster's own hand (CR 601.2a, 402.1).
fn from_own_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> bool {
    let from = cx.read(f.at as usize + super::super::FROM, 1) as u8;
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let slot = cx.g.regions().slots.get(usize::from(o.slot));
    super::super::origin_sig::own_hand(from, slot.map(|s| s.owner()), seat)
}

/// Whether the spell in `f` is being cast from its owner's graveyard.
fn from_own_yard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> bool {
    let from = cx.read(f.at as usize + super::super::FROM, 1) as u8;
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let owner =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map(|s| s.owner());
    from == crate::exec::zone_code::GRAVEYARD && owner == Some(seat)
}

/// Whether the cast in `f` is using the card's own graveyard-alternative-cost permission alone.
fn yard_alt_cast<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> bool {
    let prog = cx.env.derive.prog;
    cx.g.regions()
        .slots
        .get(usize::from(o.slot))
        .is_some_and(|s| {
            s.cast_as == super::YARD
                && gx_view::chars::casting_active(prog, s.card, s.face).any(Casting::yard_alt)
        })
}

/// Whether the face of stack object `o` has an alternative-cost record whose
/// condition holds for the cast in frame `f` (CR 118.9, 601.2b).
pub(super) fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> bool {
    let prog = cx.env.derive.prog;
    let Some((card, face)) = face_of(cx.g, o) else {
        return false;
    };
    let Some(rec) = alt_record(prog, card, face) else {
        return false;
    };
    // CR 702.185a: a warp cost is offered only when cast from the hand, or from the graveyard
    // when the card's own ability allows casting it from there using its warp ability
    // (the wrong engine `WarpCostFromExile` offers it from any zone).
    let yard_ok = gx_view::chars::casting_active(prog, card, face).any(Casting::yard_alt);
    if prog.has_alt_riders()
        && prog.alt_rider(card, face) == gx_prog::casting::rider::WARP
        && !from_own_hand(cx, f, o)
        && !(yard_ok && from_own_yard(cx, f, o))
        && !gx_state::mutant::on("warp-cost-from-exile")
    {
        return false;
    }
    let rec = *rec.1;
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    if timed(cx.g, seat, own_keyword(prog, card, face)) == Some(false) {
        return false;
    }
    allowed(cx, (seat, o.slot), (card, face), &rec).unwrap_or(false)
}

/// Whether the condition beside the alternative cost `rec` holds, asked with the card on the stack as
/// the cost is chosen there (CR 118.9, 601.2a, 601.2b).
fn allowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    card_face: (u16, u8),
    rec: &Casting,
) -> Result<bool, StepError> {
    Ok(affinity::holds_there(cx, (seat, slot), card_face, rec)?
        || gx_state::mutant::on("alt-cost-condition-ignored"))
}

/// The announce stage's alternative-cost question for spell `o` (CR 601.2b,
/// 118.9, 601.2f): asked only while both ways can be paid and have feasible
/// targets. When only one way works, the cast takes it with no question (05
/// "no dead end"); `None` goes on with the stage.
pub(super) fn announce<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
    spell: &Spell<'_>,
) -> Result<Option<Flow>, StepError> {
    let only = ruled::take_using(cx, f)?;
    let rec = face_of(cx.g, o)
        .and_then(|(c, fa)| alt_record(cx.env.derive.prog, c, fa))
        .map(|(_, r)| *r)
        .filter(Casting::has_alt_targets);
    let printed_tgts = match rec {
        Some(r) => candidates::targets_skip(cx, spell, o.slot, seat, r.paid_targets)?,
        None => true,
    };
    let paid = printed_tgts
        && match kick::Pay::build(cx, f, seat, spell, (o, false))? {
            Some(p) => p.pays_total(cx, seat, [0; 8])?,
            None => false,
        };
    // CR 601.2b, 601.2c: the printed cost is a way to cast it only if an X the caster
    // can pay leaves every target a legal object. A graveyard cast by a `yard_alt`
    // permission allows only its blitz/warp alternative cost (CR 702.152a, 702.185a).
    let yard_only = yard_alt_cast(cx, o);
    if yard_only && gx_state::mutant::on("yard-alt-casts-printed") {
        let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
        cx.set(f.at as usize + FLAGS, 1, u64::from(fl | flag::ALT_ASKED))?;
        return Ok(None);
    }
    let now = printed_now(cx, f, (o, seat, spell))?;
    let printed = !yard_only && only == 0 && paid && now && printed_x(cx, f, o, seat, spell)?;
    // The wrong engine (scoped point `AltPrintedOfferedUnpayable`) asks
    // whatever the printed cost's payability.
    if gx_state::mutant::on("alt-printed-offered-unpayable") {
        return Ok(Some(ask(seat)));
    }
    if given(cx, f, o, 0).is_some() {
        let ways = of_all(cx, f, (o, seat, spell), (printed, now, only))?;
        if ways.count_ones() > 1 {
            ruled::keep(cx, f, ways)?;
            return Ok(Some(ask(seat)));
        }
        // With none of them the cast goes on for its mana cost, and is taken back there (CR 734.1).
        take(cx, f, o, ways.checked_ilog2().unwrap_or(0))?;
        return Ok(None);
    }
    let mut alt = !printed;
    if printed {
        // The wrong engine (scoped point `AltOfferedUnpayable`) asks though
        // the alternative cannot be paid.
        if gx_state::mutant::on("alt-offered-unpayable") || own_pays(cx, f, o, seat, spell)? {
            // CR 601.2f, 601.2h: nor a cost that cannot be paid with what the targets add.
            match costmods::taxed::whole::announced::optional::only_cost(cx, f, (o, spell))? {
                Some(only) => alt = only,
                None => return Ok(Some(ask(seat))),
            }
        }
    }
    take(cx, f, o, alt.into())?;
    Ok(None)
}

/// The `n`-th cost that a rule gives for the cast in frame `f`, and the permanent that gives it (CR 118.9).
pub(super) fn given<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    n: u8,
) -> Option<(ruled::RecAt, ObjRef)> {
    if !ruled::any(cx.env.derive.prog) {
        return None;
    }
    let s = *cx.g.regions().slots.get(usize::from(o.slot))?;
    if !ruled::open(s.cast_as) {
        return None;
    }
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    ruled::nth(cx, (seat, Some(f)), (o.slot, s.card, s.face), n).ok()?
}

/// The answers of the question that frame `f` stands at, as bits: 0 for the mana cost, 1 for the alternative cost of
/// the face's own, and from [`GIVEN`] on the costs that a rule gives. With no such one, both can be paid.
pub(super) fn ways<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u16 {
    match ruled::asked(cx, f) {
        0 => 0b11,
        ways => ways,
    }
}

/// The first answer that names a cost given by a rule.
const GIVEN: u32 = 2;

/// [`ways`] where a rule gives a cost, asked before the question is: `printed` whether the mana cost can be paid, `now`
/// whether a cost without a time of its own can ([`printed_now`]), `only` the one keyword whose costs count, if any.
fn of_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat, spell): (ObjRef, u8, &Spell<'_>),
    (printed, now, only): (bool, bool, u8),
) -> Result<u16, StepError> {
    let prog = cx.env.derive.prog;
    let mut can = u16::from(printed);
    let own = face_of(cx.g, o).map_or(0, |(c, fa)| own_keyword(prog, c, fa));
    let open = |g: &mut G, k: u8| of_keyword(only, k) && (now || timed(g, seat, k).is_some());
    if open(cx.g, own) && offered(cx, f, o) && own_pays(cx, f, o, seat, spell)? {
        can |= 2;
    }
    let mut v = GIVEN;
    while let Some((at, _)) = given(cx, f, o, (v - GIVEN) as u8) {
        if v == u16::BITS {
            // The question has an answer for so many costs: one more is a counted stall, never left out.
            return Err(stall(CapacityExceeded {
                what: Capacity::ListSize,
                need: v + 1,
                free: u16::BITS,
            }));
        }
        if open(cx.g, at.of(prog).map_or(0, Casting::given_keyword)) {
            ruled::put(cx, f, Some(at))?;
            let ok = given_pays(cx, f, o, seat, spell);
            ruled::put(cx, f, None)?;
            can |= u16::from(ok?) << v;
        }
        v += 1;
    }
    // CR 601.2f, 601.2h: nor a cost that cannot be paid with what the targets add.
    let mut no = 0;
    for v in (0..u16::BITS).filter(|v| can >> v & 1 != 0) {
        let at = f.at as usize + FLAGS;
        let fl = cx.read(at, 1);
        match v.checked_sub(GIVEN) {
            Some(n) => {
                let way = given(cx, f, o, n as u8);
                ruled::put(cx, f, way.map(|(at, _)| at))?;
            }
            None if v == 1 => cx.set(at, 1, fl | u64::from(flag::ALT))?,
            None => {}
        }
        let r = costmods::taxed::whole::announced::optional::refused(cx, f, (o, spell));
        ruled::put(cx, f, None)?;
        cx.set(at, 1, fl)?;
        no |= u16::from(r?) << v;
    }
    Ok(if no == can { can } else { can & !no })
}

/// Whether the alternative cost of the face's own can be paid and leaves the spell its targets.
fn own_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    let rec = face_of(cx.g, o).and_then(|(c, fa)| alt_record(cx.env.derive.prog, c, fa));
    let rec = rec.map(|(_, r)| *r).filter(Casting::has_alt_targets);
    let targets = match rec {
        Some(r) => candidates::targets_skip(cx, spell, o.slot, seat, r.unpaid_targets)?,
        None => true,
    };
    Ok(targets && alt_payable(cx, f, o, seat, spell)? && alt_x(cx, o, seat, spell)?)
}

/// Whether the given cost in frame `f` can be paid and leaves the spell its targets, those of its printed text; its X
/// is 0 (CR 107.3b, 601.2c).
fn given_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    use candidates::feasible::x;
    let rec = face_of(cx.g, o).and_then(|(c, fa)| alt_record(cx.env.derive.prog, c, fa));
    let skip = rec.map_or(0, |(_, r)| r.paid_targets);
    Ok(
        (skip == 0 || candidates::targets_skip(cx, spell, o.slot, seat, skip)?)
            && (!x::varies(cx, spell, o.slot)?
                || x::completable(cx, spell, (o.slot, seat, 0), (true, false))?)
            && alt_priced(cx, f, o, seat, spell)?,
    )
}

/// The cast in frame `f` is for the cost that answer `v` names ([`ways`]).
pub(super) fn take<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    v: u32,
) -> Result<(), StepError> {
    if let Some(n) = v.checked_sub(GIVEN) {
        let way = given(cx, f, o, n as u8).ok_or(StepError::OutOfRange)?;
        let (card, face) = face_of(cx.g, o).ok_or(StepError::OutOfRange)?;
        let seat = cx.read(f.at as usize + SEAT, 1) as u8;
        ruled::take(cx, f, (seat, o.slot, card, face), way)?;
        // CR 702.185a: a given cost of a keyword is that keyword's cost.
        let keyword = ruled::paid(cx, f, o).map_or(0, |c| c.given_keyword());
        // Engine point: wrong, nothing says which cost was paid.
        if keyword != 0 && !gx_state::mutant::on("given-keyword-cost-not-marked") {
            super::designate_alt(cx, o, Some(keyword))?;
        }
    } else if ruled::asked(cx, f) != 0 {
        ruled::keep(cx, f, 0)?;
    }
    let at = f.at as usize + FLAGS;
    let own = if v == 1 { flag::ALT } else { 0 };
    let fl = cx.read(at, 1) as u8;
    cx.set(at, 1, u64::from(fl | flag::ALT_ASKED | own))?;
    if v == 1 {
        super::designate_alt(cx, o, None)?;
    }
    Ok(())
}

/// Whether the caster can pay some X at the printed cost of spell `o` that leaves every
/// target a legal object (CR 601.2b, 601.2c, 107.3a). Asked only while the targets of `o`
/// can change with X; the frame's `ALT` flag is not set yet.
fn printed_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    use candidates::feasible::x;
    if !x::varies(cx, spell, o.slot)? {
        return Ok(true);
    }
    let Some(least) = x::first(cx, spell, (o.slot, seat, 0), (false, false))? else {
        return Ok(false);
    };
    let top = crate::control::cast::announce::x_max(cx, f, seat, (spell, o), None)?;
    if top.short != 0 {
        let of = (spell, o.slot, seat, false);
        return Ok(costmods::by_x::next(cx, of, top, least.into())?.is_some());
    }
    Ok(u16::from(least) <= top.most)
}

/// Whether some X at the alternative cost of spell `o` leaves every target a legal object
/// (CR 601.2c): one its leg allows, or X = 0 when that cost holds none (107.3b).
fn alt_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    use candidates::feasible::x;
    Ok(!x::varies(cx, spell, o.slot)?
        || x::completable(cx, spell, (o.slot, seat, 0), (false, true))?)
}

/// Whether the alternative cost of spell `o` can be paid (CR 601.2b, 601.2f,
/// 118.9): its total under the cost modifiers from the caster's mana, and a tap
/// leg with `n` candidates that each leave the total payable. The frame's `ALT`
/// flag is set for the pricing and put back.
fn alt_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    let at = f.at as usize + FLAGS;
    let fl = cx.read(at, 1);
    cx.set(at, 1, fl | u64::from(flag::ALT))?;
    let r = alt_priced(cx, f, o, seat, spell);
    cx.set(at, 1, fl)?;
    r
}

fn alt_priced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    let Some(p) = kick::Pay::build(cx, f, seat, spell, (o, false))? else {
        return Ok(false);
    };
    let given = ruled::paid(cx, f, o);
    if given.is_some()
        && let Some(said) = p.searched(cx, seat, &[0; 8])
    {
        return Ok(said);
    }
    if !p.pays_total(cx, seat, [0; 8])? {
        return Ok(false);
    }
    let prog = cx.env.derive.prog;
    let Some((card, face)) = face_of(cx.g, o) else {
        return Ok(true);
    };
    let own = alt_record(prog, card, face).map(|(_, r)| *r);
    let Some(rec) = given.or(own) else {
        return Ok(true);
    };
    if rec.alt.kind == 0 {
        return Ok(true);
    }
    if !super::given::room(cx, f, (o, seat), &rec.alt)? {
        return Ok(false);
    }
    let Some(base) = super::base(cx, f, o, spell) else {
        return Ok(false);
    };
    // The spell is on the stack already: its timing was tested at the listing.
    let priced = Spell {
        cost: base,
        timing: Timing::Instant,
        ..*spell
    };
    let id = (o.slot, card, face);
    Ok(leg_payable::<_, _, _, _, true, false>(
            cx, seat, id, &priced, &rec.alt, given.is_none())?
            // As in the listing ([`pays`]).
            || (rec.alt.kind == leg::TAP_UNTAPPED && p.judged(cx, seat)))
}
