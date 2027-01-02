//! `gx-core::control::cast::origin::alt_ask`: the alternative-cost question of the announce stage (CR 601.2b, 118.9).
//!
//! The announce stage offers, lists and answers the choice between the
//! printed cost, the face's alternative cost and those that a rule gives
//! ([`super::ruled`]), and `COMMIT` designates the face's own if it was used.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::spell::Spell;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::candidates::feasible::x;
use super::{FLASHBACK, MADNESS, alt_cast, foretell, given};
use crate::control::cast::{FLAGS, SEAT, flag};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::trigger::miracle;
use gx_prog::casting::alt;

/// The face's alternative-cost record and its ordinal among the face's
/// casting records (CR 601.2b, 118.9). One `prog.casting` scan, and
/// none when the program has no casting record.
pub(in crate::control::cast) fn alt_record(
    prog: &dyn gx_view::derive::Program,
    card: u16,
    face: u8,
) -> Option<(usize, &gx_prog::casting::Casting)> {
    if !prog.has_casting() {
        return None;
    }
    prog.casting(card, face)
        .iter()
        .enumerate()
        .find(|(_, c)| c.alternative())
}

/// The card and face of stack object `o`.
pub(in crate::control::cast) fn face_of<G: GameStore>(g: &mut G, o: ObjRef) -> Option<(u16, u8)> {
    g.regions()
        .slots
        .get(usize::from(o.slot))
        .map(|s| (s.card, s.face))
}

/// Whether the alternative-cost question is offered for stack object `o`
/// (CR 601.2b, 118.9a): the program has casting records, the frame is neither
/// free nor already asked, the cast is not itself an alternative cost (a
/// flashback or face-down cast, CR 702.34a, 702.37c: only one alternative cost
/// applies to a spell) and its face has an alternative-cost record, or a rule
/// gives one. One `prog.casting` scan, and none for a program with no casting
/// record.
fn alt_offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> bool {
    let prog = cx.env.derive.prog;
    if !prog.has_casting()
        || cx.read(f.at as usize + FLAGS, 1) as u8 & (flag::FREE | flag::ALT_ASKED) != 0
    {
        return false;
    }
    let as_ =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map(|s| s.cast_as);
    if matches!(
        as_,
        Some(
            FLASHBACK
                | given::CAST_AS
                | MADNESS
                | foretell::CAST_AS
                | gx_state::event::emit::cast_as::FACE_DOWN
        )
    ) {
        return false;
    }
    // CR 118.9a: so is an escape, harmonize or mayhem cost the card was given.
    if super::super::price::how(cx, f.at.into()).is_some()
        && !gx_state::mutant::on("given-cost-and-another")
    {
        return false;
    }
    // CR 118.9a: {2} instead of the mana cost is an alternative cost.
    !super::exile_permit::for_two(cx.g, o.slot)
        && (alt_cast::offered(cx, f, o) || alt_cast::given(cx, f, o, 0).is_some())
}

/// Whether the cast of `o` has an alternative cost, or a way to pay a
/// required cost, to choose at the announce stage (CR 601.2b, 118.8).
pub(in crate::control::cast) fn wants_announce<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> bool {
    alt_offered(cx, f, o) || crate::control::cast::required_cost::wants(cx, f, o)
}

/// Whether the announce stage is asking the alternative-cost question for
/// stack object `o` (CR 601.2b).
pub(super) fn alt_pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> bool {
    alt_offered(cx, f, o)
}

/// The announce stage's own work for the cast frame `f` of spell `o`
/// (CR 601.2b): `Some(flow)` when it poses a decision or waits, `None` to
/// go on as the printed cast does. Poses the alternative-cost question first,
/// before kickers, modes and X; `None` when the face offers none.
pub(in crate::control::cast) fn announce<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Result<Option<Flow>, StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    // CR 601.2b, 702.35a: a madness cast's alternative cost is already chosen, so designate it
    // before targets and division (CR 601.2c, 601.2d) can read `AltCostPaid(Madness)`.
    if cx
        .g
        .regions()
        .slots
        .get(usize::from(o.slot))
        .is_some_and(|s| s.cast_as == MADNESS)
        && !gx_state::mutant::on("madness-alt-cost-late")
    {
        designate_alt(cx, o, None)?;
    }
    if alt_pending(cx, f, o)
        && let Some(flow) = alt_cast::announce(cx, f, o, seat, spell)?
    {
        return Ok(Some(flow));
    }
    // CR 601.2b, 601.2c, 734: a cast whose every X leaves a target spec
    // empty (a cast during a resolution, for free, which the listing did not
    // price) cannot be completed and is reversed.
    let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
    let alt = fl & flag::ALT != 0;
    let free = fl & flag::FREE != 0
        || super::exile_permit::paid_two(cx.g, o.slot)
        || super::ruled::of_frame(cx, f).is_some();
    if x::needs(cx, spell, o.slot, alt)
        && !x::completable(cx, spell, (o.slot, seat, 0), (free, alt))?
    {
        return crate::control::cast::abandon(cx, f).map(Some);
    }
    // CR 601.2b, 118.8: then a required cost paid one way of several.
    crate::control::cast::required_cost::announce(cx, f, (o, seat), spell)
}

/// Lists the ways to pay when the announce stage asks the
/// alternative-cost question (CR 601.2b, 118.9): 0 the printed cost, 1 the
/// alternative, and those a rule gives after them ([`alt_cast::ways`]).
/// `false` when it is not asking it.
pub(in crate::control::cast) fn alt_list<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    sink: &mut Sink,
) -> bool {
    if !alt_pending(cx, f, o) {
        return false;
    }
    let ways = alt_cast::ways(cx, f);
    let mut listed = (0..u16::BITS).filter(|v| ways >> v & 1 != 0);
    listed.all(|v| sink.push(code(class::CHOOSE, v)));
    true
}

/// Answers the alternative-cost question (CR 601.2b, 118.9): 0 keeps the
/// printed cost, 1 takes the alternative, both recorded in the frame's
/// flags, and a higher answer the cost a rule gives. `false` when the question
/// is not pending or the answer is none of its class.
pub(in crate::control::cast) fn alt_answer<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    action: u32,
) -> Result<bool, StepError> {
    if !alt_pending(cx, f, o) {
        return Ok(false);
    }
    if class_of(action) != class::CHOOSE {
        return Ok(false);
    }
    let v = arg_of(action);
    let ways = alt_cast::ways(cx, f);
    if ways.checked_shr(v).is_none_or(|w| w & 1 == 0) {
        return Err(StepError::OutOfRange);
    }
    alt_cast::take(cx, f, o, v)?;
    Ok(true)
}

/// Alt-branch inactive target mask for the printed branch of `(card, face)`.
#[inline(always)]
pub(in crate::control::cast) fn alt_skip<const CASTING: bool>(
    prog: &dyn Program,
    (card, face): (u16, u8),
    spell: &Spell<'_>,
) -> u8 {
    if CASTING && !spell.targets.is_empty() {
        inactive_alt_mask_for(prog, card, face, false)
    } else {
        0
    }
}

/// Inactive target mask of `(card, face)` for `alt_paid` (CR 118.9, 601.2c).
#[cold]
#[inline(never)]
pub(in crate::control::cast) fn inactive_alt_mask_for(
    prog: &dyn Program,
    card: u16,
    face: u8,
    alt_paid: bool,
) -> u8 {
    prog.casting(card, face)
        .iter()
        .find(|c| c.alternative())
        .map_or(0, |c| c.inactive_targets(alt_paid))
}

/// Whether stack object `o` was cast for any alternative cost: its `facts::ALT` (CR 118.9, 707.10).
#[inline]
pub(in crate::control::cast) fn alt_paid_of<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef) -> bool {
    gx_state::facts::get(crate::facts::of(g, None, o.to_u32()), gx_state::facts::ALT) != 0
}

/// Inactive alt-branch target mask of stack object `o` (CR 118.9, 601.2c,
/// 702.96a, 702.148a); callers gate on `has_casting`.
#[cold]
#[inline(never)]
pub(crate) fn inactive_alt_mask<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    o: ObjRef,
) -> u8 {
    // Engine point (CR 702.96b): an overloaded spell keeps the targets of its
    // printed text.
    if gx_state::mutant::on("overload-asks-targets") {
        return 0;
    }
    let Some((card, face)) = g
        .regions()
        .slots
        .get(usize::from(o.slot))
        .filter(|s| s.stack_source == 0)
        .map(|s| (s.card, s.face))
    else {
        return 0;
    };
    prog.casting(card, face)
        .iter()
        .find(|c| c.alternative() && c.has_alt_targets())
        .map_or(0, |c| {
            let facts = crate::facts::of(g, None, o.to_u32());
            c.inactive_targets(gx_state::facts::cast_for(facts, u64::from(c.alt_cost())))
        })
}

/// Which alternative cost ([`alt`]) face `face` of `card` is cast for, 0 for a face with none
/// (CR 118.9): the one a rider stands on is named by the rider.
/// It reads the card's own records: a card with one of its own that is cast for a cost another card gives
/// it (an escape, 27e0948b and 29931e18, both off) would be marked with its own, which is wrong.
fn cost_of(prog: &dyn gx_view::derive::Program, card: u16, face: u8) -> u8 {
    let rec = prog.casting(card, face).iter().find(|c| c.alt_cost() != 0);
    match (rec, alt::of_rider(prog.alt_rider(card, face))) {
        (Some(c), r) if c.alternative() && r != 0 => r,
        (c, _) => c.map_or(0, |c| c.alt_cost()),
    }
}

/// CR 601.2b, 118.9: designate which alternative cost cast the spell
/// (D-ARCH1 rule 2, "alternative cost used"): its [`alt`] in
/// `facts::ALT`, on the stack object under the cast's undo mark. The stack
/// object's facts carry to the permanent through `facts::CARRY_MASK`.
///
/// Limit: past madness, the cost is the one PRINTED on the face ([`cost_of`]), not the one the
/// permission used names. One that another card grants is `given`, as an escape (`given::costed::mark`); a foretold
/// card with an alternative cost would be written as the printed one. No card that makes one of such a face
/// compiles.
pub(in crate::control::cast) fn designate_alt<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    given: Option<u8>,
) -> Result<(), StepError> {
    if alt_paid_of(cx.g, o) {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let slot = cx.g.regions().slots.get(usize::from(o.slot)).copied();
    let cost = slot.map_or(0, |s| match s.cast_as {
        _ if let Some(cost) = given => cost,
        // CR 702.94a, 118.9a: for a given miracle, whatever other cost the card prints.
        MADNESS if miracle::given_cost(cx.g, prog, o.slot).is_some() => 0,
        // Engine point (CR 702.35b): wrong, a madness cast leaves no mark of its cost.
        MADNESS if gx_state::mutant::on("madness-branch-unpaid") => 0,
        MADNESS => alt::MADNESS,
        // CR 702.152a, 702.185a: a graveyard cast by a blitz/warp permission designates that
        // alternative cost so its rider fires on entry.
        super::YARD
            if gx_view::chars::casting_active(prog, s.card, s.face)
                .any(gx_prog::casting::Casting::yard_alt) =>
        {
            cost_of(prog, s.card, s.face)
        }
        // Engine point (CR 601.3): wrong, a cast by its own permission leaves no mark.
        super::YARD if !gx_state::mutant::on("own-yard-cast-not-marked") => alt::OWN_YARD,
        _ => cost_of(prog, s.card, s.face),
    });
    let cost = if cost == 0 && foretell::was(cx.g, o) {
        alt::FORETELL
    } else {
        cost
    };
    if cost == 0 {
        return Ok(());
    }
    let bt = cx.batch()?;
    let ev = Event::new(K::Designate, bt)
        .with_a(o.to_u32())
        .with_seat(gx_state::event::SEAT_NONE)
        .with_c(u32::from(gx_state::facts::id::ALT_COST) | (u32::from(cost) << 8));
    cx.emit_with(&ev, &[])?;
    Ok(())
}
