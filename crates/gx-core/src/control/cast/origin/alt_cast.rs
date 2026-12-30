//! `gx-core::control::cast::origin::alt_cast`: a spell its caster can pay
//! only by its alternative cost (CR 601.2b, 118.9), and an alternative cost
//! under a battlefield-count condition (CR 118.9, 601.2f).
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
//! led to a cost it cannot pay). **The condition** ([`offered`]): an
//! alternative cost whose record has a condition beside it is offered only
//! while that holds ("if there are thirteen or more creatures on the battlefield").
//!
//! Cost: a program with no casting record pays nothing (its listing never
//! reaches this test, `cast::castable`); a face with no alternative record
//! one record scan. The tap-leg guard computes the potential once per candidate, only
//! for a card whose mana cost cannot be paid.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::{Leg, Spell, Timing, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{
    FLAGS, Listing, SEAT, SlotWalk, UNCASTABLE, affinity, ask, candidates, costmods, costs, flag,
    kick, total, turn_bound,
};
use super::{alt_record, face_of, printed_testable_for};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, commander};

/// The listing's alternative-cost test, out of line, asked by
/// `cast::castable` for a program with casting records once the printed
/// cast fails: the face's
/// `ALTERNATIVE` record, its condition, and the printed cast's other tests
/// with the record's cost (plus a commander's tax, CR 903.8) as the mana cost.
/// With `instant` its timing doesn't matter (CR 608.2g).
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
    let command = !in_hand && commander::from_command(cx.g, seat, slot);
    let rider = if prog.has_alt_riders() {
        prog.alt_rider(card, face)
    } else {
        0
    };
    // CR 702.190a: a sneak cost may be paid only in the caster's own declare blockers step.
    let sneak = rider == gx_prog::casting::rider::SNEAK;
    if sneak && !sneak_step(cx.g, seat) {
        return Ok(false);
    }
    // CR 702.185a: a warp cost may be paid only from the caster's hand.
    if rider == gx_prog::casting::rider::WARP {
        let hand = gx_state::zone::hand(usize::from(seat));
        if !cx
            .g
            .regions()
            .slots
            .get(usize::from(slot))
            .is_some_and(|s| s.zone == hand)
        {
            return Ok(false);
        }
    }
    let Some(mut spell) = prog.spell(card, face).filter(|_| in_hand || command) else {
        return Ok(false);
    };
    // CR 305.9, 601.3: an uncastable type or a turn bound refuses it
    // whatever cost is paid.
    if prog.face(card, face).types & UNCASTABLE != 0
        || !turn_bound::allows(cx, (seat, slot), (card, face))?
        || !allowed(cx, (seat, slot), (card, face), &rec)?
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
    if sneak || instant {
        spell.timing = Timing::Instant;
    }
    memo.way = Some(super::super::Way::Alternative);
    let ok = pays(cx, seat, (slot, card, face), &spell, &rec.alt, memo);
    memo.way = None;
    ok
}

/// Whether it is `seat`'s own declare blockers step (CR 509, 702.190a).
fn sneak_step<G: GameStore>(g: &mut G, seat: u8) -> bool {
    let t = &g.regions().turn_plan;
    t.active == seat && t.cursor == crate::control::step::id::BLOCKERS
}

/// Whether the printed cost of the spell `o` is a way to cast it now (CR 307.5, 702.190a): a
/// sneak spell offered in the declare blockers step may have no other time for its mana cost.
fn printed_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some((card, face)) = face_of(cx.g, o).filter(|_| prog.has_alt_riders()) else {
        return Ok(true);
    };
    Ok(prog.alt_rider(card, face) != gx_prog::casting::rider::SNEAK
        || spell.timing == Timing::Instant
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
    // CR 118.3, 118.8, 118.9d: `printed_testable_for` enforces required additional
    // costs and prices the mana of a cost choice's way into `spell`.
    let paid = memo.with_leg(cx, (seat, slot, face), l, |cx, memo| {
        printed_testable_for(cx, seat, id, spell, memo, (false, 1))
    })?;
    if !paid {
        return Ok(false);
    }
    if l.kind == 0 || leg_payable::<_, _, _, _, MODS, FLEX>(cx, seat, id, spell, l, true)? {
        return Ok(true);
    }
    // A walk without what the leg taps leaves out its abilities with no `{T}`, and those that give up
    // another permanent for them (CR 601.2g).
    let tap = l.kind == leg::TAP_UNTAPPED && memo.contested();
    Ok(tap && memo.asks(cx, (seat, slot, face), None))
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
    if l.kind == leg::LIFE {
        return Ok(crate::control::pay::can_pay_life(cx, seat, i32::from(l.n)));
    }
    if l.kind == gx_prog::spell_legs::REVEAL_HAND {
        return Ok(true);
    }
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
        return Ok(costs::count(cx, o, seat, l)? >= l.n);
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
    // CR 702.185a: a warp cost is offered only when cast from the hand
    // (the wrong engine `WarpCostFromExile` offers it from any zone).
    if prog.has_alt_riders()
        && prog.alt_rider(card, face) == gx_prog::casting::rider::WARP
        && !from_own_hand(cx, f, o)
        && !gx_state::mutant::on("warp-cost-from-exile")
    {
        return false;
    }
    let rec = *rec.1;
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    if prog.has_alt_riders()
        && prog.alt_rider(card, face) == gx_prog::casting::rider::SNEAK
        && !sneak_step(cx.g, seat)
    {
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
    rec: &gx_prog::casting::Casting,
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
    let rec = face_of(cx.g, o)
        .and_then(|(c, fa)| alt_record(cx.env.derive.prog, c, fa))
        .map(|(_, r)| *r)
        .filter(|r| r.has_alt_targets());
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
    // can pay leaves every target a legal object.
    let printed = paid && printed_now(cx, o, seat, spell)? && printed_x(cx, f, o, seat, spell)?;
    // The wrong engine (scoped point `AltPrintedOfferedUnpayable`) asks
    // whatever the printed cost's payability.
    if gx_state::mutant::on("alt-printed-offered-unpayable") {
        return Ok(Some(ask(seat)));
    }
    let at = f.at as usize + FLAGS;
    let fl = cx.read(at, 1) as u8;
    let mut alt = !printed;
    if printed {
        let alt_tgts = match rec {
            Some(r) => candidates::targets_skip(cx, spell, o.slot, seat, r.unpaid_targets)?,
            None => true,
        };
        // The wrong engine (scoped point `AltOfferedUnpayable`) asks though
        // the alternative cannot be paid.
        if gx_state::mutant::on("alt-offered-unpayable")
            || (alt_tgts
                && alt_payable::<_, _, _, _>(cx, f, o, seat, spell)?
                && alt_x(cx, o, seat, spell)?)
        {
            // CR 601.2f, 601.2h: nor a cost that cannot be paid with what the targets add.
            match costmods::taxed::whole::announced::optional::only_cost(cx, f, (o, spell))? {
                Some(only) => alt = only,
                None => return Ok(Some(ask(seat))),
            }
        }
    }
    if !alt {
        cx.set(at, 1, u64::from(fl | flag::ALT_ASKED))?;
        return Ok(None);
    }
    cx.set(at, 1, u64::from(fl | flag::ALT_ASKED | flag::ALT))?;
    super::designate_alt(cx, o, None)?;
    Ok(None)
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
    if !p.pays_total(cx, seat, [0; 8])? {
        return Ok(false);
    }
    let prog = cx.env.derive.prog;
    let Some((card, face)) = face_of(cx.g, o) else {
        return Ok(true);
    };
    let Some(rec) = alt_record(prog, card, face).map(|(_, r)| *r) else {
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
    Ok(
        leg_payable::<_, _, _, _, true, false>(cx, seat, id, &priced, &rec.alt, true)?
            // As in the listing ([`pays`]).
            || (rec.alt.kind == leg::TAP_UNTAPPED && p.judged(cx, seat)),
    )
}
