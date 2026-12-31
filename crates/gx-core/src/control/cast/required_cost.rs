//! `gx-core::control::cast::required_cost`: a required additional cost with a
//! discard or a sacrifice (CR 601.2b, 601.2h, 118.8, 118.3), or paid one way
//! of several (CR 601.2b, 118.8).
//!
//! The face's `ADDITIONAL` casting record holds the part as its `alt` leg
//! ([`gx_prog::spell::leg::DISCARD`] or `SACRIFICE`) beside the mana part in
//! `pips`, which `Spell.additional` already adds to the total. Stage `COSTS`
//! pays the leg (`cast::costs`: one `Choose` per card or permanent, answered
//! by its move at once); [`refuses`] keeps a spell whose caster cannot pay it
//! out of the listing (CR 601.2b: a cost that cannot be paid cannot be
//! chosen), the spell itself never counting as a card to discard. The answer
//! is not memoised in the listing: a copy's own hand differs. The listing then
//! keeps what a required tap or sacrifice leg takes out of the mana it counts
//! ([`tap_ok`]): the permanents the leg taps, or for one that needs them there still the mana
//! abilities that would sacrifice them first (CR 601.2g, 601.2h, 118.3).
//!
//! **A choice** ([`flag::CHOICE`], "sacrifice a creature or pay {3}{B}") is one
//! record for each way to pay it, in printed order, each with its mana and its
//! part that is no mana ([`nth_way`]). The caster announces the way (CR 601.2b)
//! at stage `ANNOUNCE`, after the alternative-cost question and before kickers
//! ([`announce`], [`list`], [`answer`]): `CHOOSE i` the `i`-th. Only a way the
//! caster can pay is offered; with one, it is taken without a question. The
//! answer is two bits of the frame's `addl` word past the kick flags ([`said`]):
//! stage `TOTAL` adds the way's mana ([`pips`]), stage `COSTS` pays its leg
//! ([`of_slot`]). The listing asks about one way after another ([`ways`]) and
//! reads each as any required cost ([`listed`]).
//!
//! Cost: a program with no casting record never reaches this module; a face
//! with none pays one record scan.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::casting::{Casting, MAX_PER_FACE, flag};
use gx_prog::part::{Does, Takes};
use gx_prog::spell::{FlexPip, Leg, Pips, Spell, leg};
use gx_prog::spell_legs;
use gx_state::event::{EmitStore, mana::CELLS};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Program, ViewId};

use super::super::question::{offered, steady};
use super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{ADDL_AT, Listing, abandon, ask, blight_leg, costs, kick};
use crate::control::activate::costs::{evidence, power};
use crate::control::activate::{
    HandFor, Met, SLOT_WORDS, buries, digs, pays_for_taps, try_potential_into_without_life,
};
use crate::control::real;
use crate::legal::{Sink, arg_of, class, class_of, code};

/// Where the frame's `addl` word, past the kick flags (`kick::MASK`), holds the way a cost choice is paid:
/// its number and one more, 0 while it is not announced (CR 601.2b, 118.8).
const WAY_AT: u32 = 14;
const _: () = assert!(MAX_PER_FACE < 1 << (u16::BITS - WAY_AT));

/// The way of a cost choice that is not announced.
pub const UNSAID: u8 = u8::MAX;

/// The way of a spell that is cast face down: it has no cost of its face's own (CR 708.4).
pub(in crate::control) const DOWN: u8 = UNSAID - 1;

/// What `addl` holds once the `way`-th way is announced.
const fn said(way: u8) -> u16 {
    (way as u16 + 1) << WAY_AT
}

/// The way that `addl` holds, or [`UNSAID`].
pub const fn way_of(addl: u16) -> u8 {
    ((addl >> WAY_AT) as u8).wrapping_sub(1)
}

/// The `way`-th way to pay the cost choice among the casting records `recs`, in printed order; `None` past the
/// last, and for a face without a choice (CR 601.2b, 118.8).
pub fn nth_way(recs: &[Casting], way: u8) -> Option<&Casting> {
    recs.iter().filter(|c| c.choice()).nth(way.into())
}

/// Whether `test` holds for the cast of the card in `slot` with the cost choice of its face paid one of its ways,
/// each asked about by itself (CR 601.2b, 118.8); without a choice it is asked once, as way 0. The hand cards
/// that a way takes or shows make no mana for it (CR 118.3, 601.2h). A cast whose own way keeps some already
/// keeps those.
pub(super) fn any_way<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    mut test: impl FnMut(
        &mut Ctx<'_, '_, J, L, G, C>,
        &mut Listing<MODS, FLEX>,
        u8,
    ) -> Result<bool, StepError>,
) -> Result<bool, StepError> {
    let recs = cx.env.derive.prog.casting(card, face).iter();
    let ways = recs.filter(|c| c.choice()).count() as u8;
    if ways == 0 {
        return test(cx, memo, 0);
    }
    let kept = matches!(cx.env.hand_for, HandFor::Kept(_));
    // The wrong engine (point `cost-choice-first-way-only`) asks about no other way.
    let first = gx_state::mutant::on("cost-choice-first-way-only");
    for way in 0..if first { 1 } else { ways } {
        let c = nth_way(cx.env.derive.prog.casting(card, face), way);
        let ok = match c.map(|c| c.alt) {
            Some(l) if !kept => {
                memo.with_leg(cx, (seat, slot, face), &l, |cx, memo| test(cx, memo, way))?
            }
            _ => test(cx, memo, way)?,
        };
        if ok {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The part that is no mana of the required additional cost of face `face` of `card`, if any, a choice being
/// paid the `way`-th way.
fn of_face(prog: &dyn Program, card: u16, face: u8, way: u8) -> Option<Leg> {
    let recs = prog.casting(card, face);
    let always = recs.iter().filter(|c| c.flags & flag::ADDITIONAL != 0);
    let mut legs = always.chain(nth_way(recs, way)).map(|c| c.alt);
    legs.find(|l| l.kind != 0)
}

/// The leg of the required additional cost of the spell in `slot` (CR 601.2h),
/// which stage `COSTS` pays, for the frame's `addl` word.
pub(super) fn of_slot<G: EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
    addl: u16,
) -> Option<Leg> {
    let (card, face) = card_of(g, slot)?;
    // CR 601.2c, 119.4: else a per-target record's life, for the targets chosen.
    of_face(prog, card, face, way_of(addl)).or_else(|| {
        let o = ObjRef {
            slot,
            incarnation: 0,
        };
        super::per_target::life_leg(g, prog, o)
    })
}

/// Whether the required additional cost of the spell in `slot` taps something or needs a permanent to stay, which
/// then makes no mana for it, or none by leaving (CR 118.3).
pub(super) fn takes<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16, addl: u16) -> bool {
    of_slot(g, prog, slot, addl).is_some_and(|l| l.kind == leg::TAP_UNTAPPED || uses_up(&l))
}

/// Whether the caster picks permanents for the part `l` that have to be there still once the mana is made: to
/// be sacrificed, returned, exiled, shown or given counters (CR 118.3, 601.2h). A part that takes a graveyard
/// card as well is not counted here.
fn uses_up(l: &Leg) -> bool {
    use gx_prog::part::from::{FIELD, YARD};
    let p = l.part();
    p.chosen() && p.draws(FIELD) && !p.draws(YARD)
}

/// The leg of the required additional cost of face `face` of the card in
/// `slot`, for a listing (CR 601.2b, 601.2h): a choice of costs has none yet.
pub(in crate::control) fn additional_leg<G: EmitStore>(
    prog: &dyn Program,
    g: &mut G,
    slot: u16,
    face: u8,
) -> Option<Leg> {
    leg_of(prog, g, (slot, face), UNSAID)
}

/// [`additional_leg`] for a cast that pays a choice of costs the `way`-th way.
pub(in crate::control) fn leg_of<G: EmitStore>(
    prog: &dyn Program,
    g: &mut G,
    (slot, face): (u16, u8),
    way: u8,
) -> Option<Leg> {
    let (card, _) = card_of(g, slot).filter(|_| way != DOWN)?;
    of_face(prog, card, face, way)
}

fn card_of<G: EmitStore>(g: &mut G, slot: u16) -> Option<(u16, u8)> {
    g.regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))
}

/// The mana that the way in `addl` to pay a cost choice adds to the total of the spell in `slot` (CR 601.2f,
/// 118.8).
pub(super) fn pips<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16, addl: u16) -> Pips {
    let way = way_of(addl);
    if way == UNSAID || gx_state::mutant::on("cost-choice-mana-unpaid") {
        return [0; 8];
    }
    let recs = card_of(g, slot).map_or(&[][..], |(card, face)| prog.casting(card, face));
    nth_way(recs, way).map_or([0; 8], |c| c.pips)
}

/// Whether `seat` can pay for the spell `o` the `way`-th way `c` of its cost choice: its mana on top of the
/// total, and beside that its part that is no mana and the symbols of the mana cost (CR 601.2b, 118.3). `p` is
/// what there is to pay with.
fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat, o): (FrameRef, u8, ObjRef),
    (way, c): (u8, &Casting),
    p: Option<&kick::Pay>,
) -> Result<bool, StepError> {
    let mana = match p {
        _ if c.pips == [0; 8] => true,
        // The wrong engine (scoped point `CostChoiceAskedByOneWalk`) looks once.
        Some(p) if gx_state::mutant::on("cost-choice-asked-by-one-walk") => p.pays_extra(c.pips),
        Some(p) => p.pays_total(cx, seat, c.pips)?,
        None => false,
    };
    match p {
        _ if !mana || c.alt.kind == 0 => Ok(mana),
        Some(p) => together(cx, (f, seat, o), (&c.alt, said(way)), (p, &c.pips)),
        None => leg_payable(cx, o, seat, &c.alt),
    }
}

/// Whether the cast of `o` in frame `f` can be paid with part `l` too, once the caster says `answer`, and
/// `more` mana: the search is asked about the whole cost, as one object can be the part or the mana that it
/// makes, not both (CR 601.2b, 601.2g, 601.2h, 118.3). Where it does not know, what is there now decides.
pub(super) fn together<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat, o): (FrameRef, u8, ObjRef),
    (l, answer): (&Leg, u16),
    (p, more): (&kick::Pay, &Pips),
) -> Result<bool, StepError> {
    let mut there = leg_payable(cx, o, seat, l)?;
    // CR 701.59b: nobody chooses to collect evidence that the graveyard does not hold as it is, beside the
    // evidence that this cast is paid with already.
    let evidence = |l: &Leg| l.part().takes == Takes::Sum && l.part().gives();
    // Engine point (CR 702.194a, 601.2g): wrong, so it is for the power of the creatures that a teamwork taps.
    let as_it_is = evidence(l)
        || l.part().takes == Takes::Sum && gx_state::mutant::on("teamwork-counts-power-of-now");
    if as_it_is && there {
        let own = costs::own_legs(cx, f, o).into_iter().flatten();
        let mut own = own.filter(evidence);
        if let Some(own) = own.next() {
            let fits = costs::fitting(cx, (o, seat), l)?;
            there = evidence::both(cx, &fits, (own.n.into(), l.n.into()));
        }
    }
    // Engine point (CR 118.3): wrong, the part and the mana are asked about apart.
    let apart = there && gx_state::mutant::on("chosen-part-asked-apart");
    if apart || !there && (as_it_is || !refilled(cx, seat, l)?) {
        return Ok(there);
    }
    let at = f.at as usize + ADDL_AT;
    let said = real::within(cx, |cx| {
        let addl = cx.read(at, 2);
        cx.set(at, 2, addl | u64::from(answer))?;
        Ok(p.searched(cx, seat, more))
    });
    Ok(said.ok().flatten().unwrap_or(there))
}

/// Whether the leg `l`, which cannot be paid now, takes cards of the graveyard, or a permanent by its
/// size, where the cost of a mana ability puts one there: mana abilities are used first (CR 601.2g, 601.2h). Whether that is enough, the
/// search says.
#[cold]
#[inline(never)]
pub(super) fn refilled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    l: &Leg,
) -> Result<bool, StepError> {
    // CR 208.1: or another one is large enough once a permanent is given up.
    let grows = steady::off::by_part(l) != 0 && steady::resizes(cx)?;
    Ok((digs(l) || grows) && buries(cx, seat)?)
}

/// The casting records of spell `o` in frame `f`, if it has a cost choice that is not announced yet.
fn pending<'a, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'a, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Option<&'a [Casting]> {
    if !cx.env.has_casting || way_of(cx.read(f.at as usize + ADDL_AT, 2) as u16) != UNSAID {
        return None;
    }
    let (card, face) = card_of(cx.g, o.slot)?;
    let recs = cx.env.derive.prog.casting(card, face);
    recs.iter().any(Casting::choice).then_some(recs)
}

/// The ways, a bit each, in which `seat` can pay the cost choice of spell `o` in frame `f`; `None` where none
/// is still to be announced (CR 601.2b, 118.8).
fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    spell: &Spell<'_>,
) -> Result<Option<u32>, StepError> {
    let Some(recs) = pending(cx, f, o) else {
        return Ok(None);
    };
    let p = kick::Pay::build(cx, f, seat, spell, (o, false))?;
    let (mut way, mut out) = (0, 0);
    while let Some(c) = nth_way(recs, way) {
        out |= u32::from(pays(cx, (f, seat, o), (way, c), p.as_ref())?) << way;
        way += 1;
    }
    Ok(Some(out))
}

/// Announces the `way`-th way to pay the cost choice of the cast in frame `f` (CR 601.2b).
fn say<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    way: u8,
) -> Result<(), StepError> {
    let at = f.at as usize + ADDL_AT;
    let addl = cx.read(at, 2);
    cx.set(at, 2, addl | u64::from(said(way)))
}

/// Whether the cast of `o` in frame `f` has a cost choice to announce.
pub(super) fn wants<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> bool {
    pending(cx, f, o).is_some()
}

/// Stage `ANNOUNCE`'s cost choice (CR 601.2b, 118.8): asks it when more than
/// one way can be paid, takes the one that can without a question, and abandons
/// the cast when none can (CR 118.6).
pub(super) fn announce<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    spell: &Spell<'_>,
) -> Result<Option<Flow>, StepError> {
    let Some(open) = open(cx, f, (o, seat), spell)? else {
        return Ok(None);
    };
    match open.count_ones() {
        0 => abandon(cx, f).map(Some),
        1 => say(cx, f, open.trailing_zeros() as u8).map(|()| None),
        _ => Ok(Some(ask(seat))),
    }
}

/// Lists the ways to pay a pending cost choice, `CHOOSE i` the `i`-th. `false`
/// when none is pending.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    spell: &Spell<'_>,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let Some(mut left) = open(cx, f, (o, seat), spell)? else {
        return Ok(false);
    };
    while left != 0 && sink.push(code(class::CHOOSE, left.trailing_zeros())) {
        left &= left - 1;
    }
    Ok(true)
}

/// Answers a pending cost choice with one of the ways that [`list`] names (CR
/// 601.2b). `false` when none is pending.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    spell: &Spell<'_>,
    action: u32,
) -> Result<bool, StepError> {
    let Some(open) = open(cx, f, (o, seat), spell)? else {
        return Ok(false);
    };
    let way = arg_of(action);
    if class_of(action) != class::CHOOSE || open.checked_shr(way).unwrap_or(0) & 1 == 0 {
        return Err(StepError::OutOfRange);
    }
    say(cx, f, way as u8).map(|()| true)
}

/// The listing's required additional cost for `(card, face)` in `slot`, a cost choice paid the `way`-th way
/// (CR 601.2b, 118.3, 118.8): `false` when `seat` cannot pay it; sets `*tap` to `way`
/// when a [`leg::TAP_UNTAPPED`] leg or one that [`uses_up`] permanents still needs [`tap_ok`]'s check against the mana it
/// leaves; where that way of a choice costs mana, `own` takes `spell` with it added. Where only cards of the
/// graveyard are wanting and a mana ability can
/// put one there, the search says whether the leg can be paid ([`refilled`]).
///
/// A mana ability can give the life that is wanting first, if the cast costs mana (CR 119.4, 601.2g):
/// whether one does, the search says later (`twice::counted`, `twice::elsewhere`). `ask` is `None` for the
/// printed cast, else the hybrid and Phyrexian symbols of the cost that is paid (CR 107.4e).
#[inline]
pub(super) fn listed<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    (spell, way): (&Spell<'p>, u8),
    (own, tap, ask): (&mut Option<Spell<'p>>, &mut Option<u8>, Option<&[FlexPip]>),
) -> Result<bool, StepError> {
    let recs = cx.env.derive.prog.casting(card, face);
    if !recs
        .iter()
        .any(|c| (c.flags & flag::ADDITIONAL != 0 && c.alt.kind != 0) || c.choice())
    {
        return Ok(true);
    }
    listed_slow(cx, (seat, slot, card, face), (spell, way), (own, tap, ask))
}

#[cold]
#[inline(never)]
fn listed_slow<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    (spell, way): (&Spell<'p>, u8),
    (own, tap, ask): (&mut Option<Spell<'p>>, &mut Option<u8>, Option<&[FlexPip]>),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let recs = prog.casting(card, face);
    if let Some(c) = nth_way(recs, way).filter(|c| c.pips != [0; 8]) {
        *own = Some(with_mana(spell, c));
    }
    let Some(l) = of_face(prog, card, face, way) else {
        return Ok(true);
    };
    let spell = own.as_ref().unwrap_or(spell);
    let mut short = false;
    if refuses(cx, seat, slot, &l, &mut short)? {
        // Whether the search says that the cast is paid, though its leg cannot be yet.
        if !refilled(cx, seat, &l)? {
            return Ok(false);
        }
        let said = match ask {
            None => offered::cast(cx, seat, (slot, face, 0), offered::With::default()),
            // CR 118.9d: a cast for another cost, or from another zone, pays it too.
            Some(symbols) => {
                offered::spell(cx, seat, (slot, card, face), (spell, symbols, way, false))
            }
        };
        return Ok(said == Some(true));
    }
    // A mana ability gives life first only if there is mana to pay.
    let free = |s: &Spell<'_>| s.cost == [0; 8] && prog.flex_pips(card, face).is_empty();
    if short && ask.is_none() && free(spell) {
        return Ok(false);
    }
    let keeps = match l.kind {
        leg::TAP_UNTAPPED => !recs.iter().any(Casting::tap_pay),
        // The wrong engine counts what is sacrificed as mana too.
        _ => uses_up(&l) && !gx_state::mutant::on("cast-sacrifice-leg-unreserved"),
    };
    *tap = keeps.then_some(way);
    Ok(true)
}

/// `spell` with the mana of the way `c` to pay its cost choice in its total (CR 601.2f, 118.8).
pub(super) fn with_mana<'p>(spell: &Spell<'p>, c: &Casting) -> Spell<'p> {
    with_pips(spell, &c.pips)
}

/// `spell` with the mana `more` in its total beside its cost (CR 601.2f).
pub(super) fn with_pips<'p>(spell: &Spell<'p>, more: &Pips) -> Spell<'p> {
    let mut s = *spell;
    for (a, p) in s.additional.iter_mut().zip(more) {
        *a = a.saturating_add(*p);
    }
    s
}

pub(super) fn slot_obj<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> ObjRef {
    let incarnation =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.incarnation);
    ObjRef { slot, incarnation }
}

/// Whether `seat` can pay required additional cost leg `l` for spell `o`
/// (CR 601.2b, 118.3, 119.4): life total (and no life-loss prohibition) for
/// [`leg::LIFE`], else at least `l.n` legal candidates.
pub(super) fn leg_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
) -> Result<bool, StepError> {
    // CR 107.3a: X may be 0, which pays nothing (of life, cards or permanents).
    if spell_legs::pays_x(l.kind) {
        return Ok(true);
    }
    if l.kind == leg::LIFE {
        return Ok(super::super::pay::can_pay_life(cx, seat, i32::from(l.n)));
    }
    // CR 701.67a: nor is anything paid for what only helps to pay the mana.
    if l.kind == spell_legs::REVEAL_HAND || l.part().does == Does::Nothing {
        return Ok(true);
    }
    if l.part().does == Does::Energy {
        return Ok(super::super::activate::costs::energy::payable(
            cx,
            seat,
            core::slice::from_ref(l),
        ));
    }
    if spell_legs::taps_power(l.kind) {
        cx.pull(ViewId::Chars)?;
        let fits = costs::fitting(cx, (o, seat), l)?;
        return Ok(power::reach(cx, &fits, (o.slot, l.kind)) >= i64::from(l.n));
    }
    costs::enough(cx, (o, seat), l, blight_leg::owed(l))
}

/// Whether `seat` cannot pay the part `l` of the required additional cost of the card in `slot`:
/// insufficient life or fewer legal candidates than the
/// leg asks (CR 601.2b, 118.3, 119.4). Life alone does not refuse it, but sets `*short` ([`listed`]).
fn refuses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
    short: &mut bool,
) -> Result<bool, StepError> {
    if gx_state::mutant::on("additional-cost-unchecked") {
        return Ok(false);
    }
    let o = slot_obj(cx, slot);
    if leg_payable(cx, o, seat, l)? {
        return Ok(false);
    }
    *short = l.kind == leg::LIFE && !super::super::pay::life_loss_prohibited(cx, seat, l.n.into())?;
    Ok(!*short)
}

/// `castable::printed`'s `pay_first` branch: tail-calls `list_help::pay_first`
/// when no required tap check applies, or delegates to cold [`pay_first_tap`].
#[inline(always)]
pub(super) fn pay_first_or_tap<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut super::Listing<MODS, FLEX>,
    seat: u8,
    id: (u16, u16, u8),
    spell: &Spell<'_>,
    tap: Option<u8>,
) -> Result<bool, StepError> {
    if CASTING && let Some(way) = tap {
        return pay_first_tap::<_, _, _, _, MODS, FLEX, CASTING>(cx, memo, seat, id, (spell, way));
    }
    super::list_help::pay_first::<_, _, _, _, MODS, FLEX, CASTING>(cx, memo, seat, id, spell)
}

#[cold]
#[inline(never)]
fn pay_first_tap<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut super::Listing<MODS, FLEX>,
    seat: u8,
    id: (u16, u16, u8),
    (spell, way): (&Spell<'_>, u8),
) -> Result<bool, StepError> {
    let ok =
        super::list_help::pay_first::<_, _, _, _, MODS, FLEX, CASTING>(cx, memo, seat, id, spell)?
            && (tap_ok::<_, _, _, _, MODS, FLEX>(cx, seat, id, (spell, way), (false, true))?
                || judged(cx, memo, seat, id, (spell, false))?);
    if !ok {
        memo.set_paid(id.1, id.2, false);
    }
    Ok(ok)
}

/// Inline fast-path gate over cold [`tap_ok`]: returns `true` at once unless `tap`, the way whose leg is to be
/// asked about.
#[inline(always)]
pub(super) fn check_tap<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut super::Listing<MODS, FLEX>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    spell: &Spell<'_>,
    (command, printed_cost, tap): (bool, bool, Option<u8>),
) -> Result<bool, StepError> {
    let Some(way) = tap else {
        return Ok(true);
    };
    let id = (slot, card, face);
    Ok(
        tap_ok::<_, _, _, _, MODS, FLEX>(cx, seat, id, (spell, way), (command, printed_cost))?
            || (printed_cost && judged(cx, memo, seat, id, (spell, command))?),
    )
}

/// Whether the payment judge says that the printed cast `id` can be paid with its required
/// additional cost, where [`tap_ok`] does not (CR 601.2g, 601.2h).
fn judged<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut super::Listing<MODS, FLEX>,
    seat: u8,
    id: (u16, u16, u8),
    (spell, command): (&Spell<'_>, bool),
) -> Result<bool, StepError> {
    if spell.x != 0 {
        // CR 107.3a, 601.2c: `spell` is priced at the least X that leaves every target a legal
        // object. A leg that reads X is not in the question at that X.
        if super::x_leg::announces_for(cx.g, cx.env.derive.prog, id.0, false)
            || gx_state::mutant::on("listing-judge-asked-for-no-x-with-a-required-cost")
        {
            return Ok(false);
        }
        let opt = super::costmods::PayOpt {
            command,
            judge: true,
            ..super::costmods::PayOpt::PRINTED
        };
        if super::costmods::pays_as(cx, memo, seat, id, spell, (opt, None, true))? {
            return Ok(true);
        }
    } else if memo.asks(cx, (seat, id.0, id.2), None) {
        return Ok(true);
    }
    // CR 601.2f: the price a target gives it, which is not the one asked for above.
    if MODS && memo.active.is_none() {
        let a = memo.active.insert(super::costmods::Active::NONE);
        super::costmods::Active::collect(cx, seat, a)?;
    }
    if !MODS || !memo.active.as_ref().is_some_and(|a| a.by_targets().1) {
        return Ok(false);
    }
    let opt = super::costmods::PayOpt {
        command,
        judge: true,
        ..super::costmods::PayOpt::PRINTED
    };
    super::costmods::eased::pays(cx, memo, seat, id, spell, (opt, true))
}

/// Whether a required additional [`leg::TAP_UNTAPPED`] leg on `(card, face)`
/// leaves `spell`'s mana cost payable once `l.n` untapped candidates are tapped
/// together (CR 601.2b, 601.2g, 601.2h); for one that [`uses_up`] permanents, once
/// `l.n` candidates are kept for it ([`kept`]). A cost choice is paid the
/// `way`-th way (CR 601.2b, 118.10: one creature is the sacrifice or the mana,
/// not both).
#[cold]
#[inline(never)]
fn tap_ok<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    id: (u16, u16, u8),
    (spell, way): (&Spell<'_>, u8),
    flags: (bool, bool),
) -> Result<bool, StepError> {
    match of_face(cx.env.derive.prog, id.1, id.2, way) {
        Some(l) if l.kind == leg::TAP_UNTAPPED || uses_up(&l) => {
            leg_leaves_mana::<_, _, _, _, MODS, FLEX>(cx, seat, id, spell, (flags, l))
        }
        _ => Ok(true),
    }
}

/// [`tap_ok`] for the leg `l` alone.
pub(super) fn leg_leaves_mana<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    id: (u16, u16, u8),
    spell: &Spell<'_>,
    (flags, l): ((bool, bool), Leg),
) -> Result<bool, StepError> {
    let (slot, card, face) = id;
    let prog = cx.env.derive.prog;
    let sac = uses_up(&l);
    if !sac && prog.casting(card, face).iter().any(Casting::tap_pay) {
        return Ok(true);
    }
    let o = slot_obj(cx, slot);
    let (mut cands, mut m, mut over) = ([0u16; costs::GUARD_MAX], 0usize, false);
    costs::each(cx, o, seat, &l, |c| {
        if let Some(x) = cands.get_mut(m) {
            *x = c.slot;
        } else {
            over = true;
        }
        m += 1;
        true
    })?;
    let n = usize::from(l.n);
    if m < n {
        // A sacrifice short of candidates is `refuses`' answer, given before.
        return Ok(sac);
    }
    let mut pays = |without: ([Option<u16>; 4], Option<Lost>)| {
        pays_without::<_, _, _, _, MODS, FLEX>(cx, seat, id, spell, flags, without)
    };
    if sac {
        // Keeping every candidate takes the most from the potential, so when
        // that pays any `n` of them do: the usual answer, in one walk.
        let all = cands.get(..m).unwrap_or(&cands);
        if pays(([None; 4], Some(kept(all.iter()))))? {
            return Ok(true);
        }
        if m == n {
            return Ok(false);
        }
    }
    let mut pays = |set: [Option<u16>; 4]| {
        pays(if sac {
            ([None; 4], Some(kept(set.iter().flatten())))
        } else {
            (set, None)
        })
    };
    if !over && n <= costs::TAP_SET_MAX {
        return costs::some_set(cands.get(..m).unwrap_or(&[]), None, n, &mut pays);
    }
    let mut have = 0u16;
    for &c in cands.iter().take(m) {
        if have >= l.n {
            break;
        }
        have += u16::from(pays([Some(c), None, None, None])?);
    }
    Ok(have >= l.n)
}

/// A potential walk's barred sources, as `activate::bar` keeps them: the
/// first half bars a source's mana abilities that take it away.
type Lost = [u32; 2 * SLOT_WORDS];

/// The [`Lost`] set of the permanents a required sacrifice keeps (CR 601.2h,
/// 118.3): the leg is paid after the mana (stage `PAY`, `costs::after_pay`), so
/// a kept permanent still taps for mana, but none of its mana abilities that
/// take it away is there, nor is it there for another source's sacrifice leg.
fn kept<'a>(slots: impl Iterator<Item = &'a u16>) -> Lost {
    let mut out = [0u32; 2 * SLOT_WORDS];
    for &c in slots {
        if let Some(w) = out.get_mut(usize::from(c) / 32) {
            *w |= 1 << (c % 32);
        }
    }
    out
}

/// Supplies [`pays_without`] asks after its first walk: two for each of the
/// eight permanents `activate::pays_for_taps` tries.
const AGAIN: usize = 16;

/// Whether `spell`'s mana cost stays payable from `seat`'s potential without
/// `skip`, and with the mana abilities `lost` bars left out: first by the walk
/// for every payment, then by the walks where one permanent a mana ability's
/// tap leg looked at chooses otherwise (CR 601.2g, 605.3a), as the listing's own
/// test asks them (`Listing::pays_held`). Each keeps `skip` and `lost`, so what
/// the cost takes is no walk's mana (CR 118.10); a kept permanent may be tapped
/// for a leg and sacrificed after (CR 701.21a).
fn pays_without<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    id: (u16, u16, u8),
    spell: &Spell<'_>,
    (command, printed_cost): (bool, bool),
    (skip, lost): ([Option<u16>; 4], Option<Lost>),
) -> Result<bool, StepError> {
    let mut m = super::Listing::<MODS, FLEX>::new();
    let (mut s, mut met) = (crate::mana::Supply::of([0; CELLS]), Met::new());
    let walk = (&mut s, Some(&mut met), None);
    try_potential_into_without_life(cx, seat, (skip, lost.as_ref(), None), (0, 0), walk)?;
    m.full = Some(s);
    if priced(cx, &mut m, seat, id, spell, (command, printed_cost))? {
        return Ok(true);
    }
    // Convoke, improvise and delve count their units beside the first walk only
    // (`convoke::units_slow`), so in another one a permanent could be both.
    let recs = cx.env.derive.prog.casting(id.1, id.2);
    // The wrong engine (point `cast-cost-leg-asks-one-walk`) asks no other walk.
    if !met.taps_again()
        || recs.iter().any(|c| c.tap_pay() || c.delve())
        || gx_state::mutant::on("cast-cost-leg-asks-one-walk")
    {
        return Ok(false);
    }
    // The wrong engine (point `cast-cost-leg-again-unkept`) lets the other
    // walks sacrifice what the cost takes.
    let lost = lost.filter(|_| !gx_state::mutant::on("cast-cost-leg-again-unkept"));
    let (mut again, mut n) = ([s; AGAIN], 0usize);
    pays_for_taps(
        cx,
        (seat, skip, lost.as_ref(), None),
        (0, 0),
        &met,
        &mut |s| {
            if let Some(x) = again.get_mut(n) {
                *x = *s;
                n += 1;
            }
            false
        },
    )?;
    for s in again.iter().take(n) {
        m.full = Some(*s);
        if priced(cx, &mut m, seat, id, spell, (command, printed_cost))? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the supply `m` holds pays `spell`'s total (CR 601.2f).
fn priced<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    m: &mut super::Listing<MODS, FLEX>,
    seat: u8,
    id: (u16, u16, u8),
    spell: &Spell<'_>,
    (command, printed_cost): (bool, bool),
) -> Result<bool, StepError> {
    let (slot, card, face) = id;
    if MODS {
        let a = m.active.insert(super::costmods::Active::NONE);
        super::costmods::Active::collect(cx, seat, a)?;
        let opt = super::costmods::PayOpt {
            command,
            printed_cost,
            branch: super::costmods::eased::Branch::Any,
            ..super::costmods::PayOpt::PRINTED
        };
        return super::costmods::pays(cx, m, seat, id, spell, opt);
    }
    let red = super::origin::listed_reduction(cx, seat, slot, (card, face))?;
    let any = super::origin::top_permit::listed(cx, m, seat, id)?;
    let symbols = m.symbols(cx.env.derive.prog, (card, face), printed_cost);
    if let Some(ok) = super::flex::listing_pays(
        cx,
        seat,
        id,
        (spell, symbols),
        m.supply(),
        (&[0; 8], &red, &[0; 8], any),
        command,
    ) {
        return Ok(ok);
    }
    let admit = super::super::admit::spell_to_be(cx, seat, (slot, card, face), None) | any.admit();
    let tax = if command {
        super::super::commander::tax(cx.g, slot)
    } else {
        0
    };
    let t = super::total::with_generic(super::locked_total(spell, &red), tax);
    Ok(m.pays(&t, admit)
        || super::convoke::pays_slow_skip(
            cx,
            (seat, Some(slot)),
            (card, face),
            m.supply(),
            &t,
            admit,
        )?)
}

/// The card or permanent the caster picked for the leg, or under the
/// `additional-cost-wrong-card` engine point the first candidate instead
/// (CR 601.2h: the caster chooses what pays the cost).
pub(super) fn first_instead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
    picked: (u16, ObjRef),
) -> Result<(u16, ObjRef), StepError> {
    if !gx_state::mutant::on("additional-cost-wrong-card") {
        return Ok(picked);
    }
    let mut first = picked;
    let mut found = false;
    costs::each(cx, o, seat, l, |c| {
        if !found {
            first = (c.slot, c);
            found = true;
        }
        !found
    })?;
    Ok(first)
}
