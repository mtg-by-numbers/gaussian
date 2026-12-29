//! `gx-core::control::activate::targets`: the targets of an activated
//! ability (CR 602.2b, 601.2c) and its timing (602.5d, 702.6a: "activate
//! only as a sorcery").
//!
//! An ability with targets goes through stage [`super::stage::TARGETS`]
//! after its `PushAbility`: the stack object is kept in the frame's
//! `modes` word (an ability announces no mode), `cursor` is the target
//! being chosen and `n_tgt` their count. Each choice is a `Choose`
//! decision of the activator listing every legal candidate, written to the
//! stack object by `StackWord` as a spell's are (601.2c), so `Resolve`
//! rechecks them alike (608.2b).
//!
//! Cost: a target-free ability never enters this module; a listed ability
//! with targets looks for one candidate per target (`joint::all`).

use core::mem::offset_of;

use gx_prog::filter::needs;
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;

use super::super::cast::candidates::feasible::{joint, x};
use super::super::cast::candidates::{self, listed, upto};
use super::super::cast::{chooser, count};
use super::super::{Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use super::costs;
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::target;

mod picks;
pub(super) mod priced;

const OBJ: usize = offset_of!(CastFrame, obj);
const CURSOR: usize = offset_of!(CastFrame, cursor);
const N_TGT: usize = offset_of!(CastFrame, n_tgt);
const SEAT: usize = offset_of!(CastFrame, seat);
/// The ability's stack object (`modes` is unused by abilities).
pub(super) const STACK_OBJ: usize = offset_of!(CastFrame, modes);

/// Whether `seat` may act at sorcery speed now (CR 307.5, 602.5d): its
/// own turn, a main phase and an empty stack.
pub(super) fn sorcery_now<G: GameStore>(g: &mut G, seat: u8) -> bool {
    let r = g.regions();
    let active = r
        .header
        .seat_fields
        .get(offset_of!(SeatHeader, active))
        .copied()
        .unwrap_or(u8::MAX);
    let c = r.turn_plan.cursor;
    let main = c == super::super::step::id::MAIN1 || c == super::super::step::id::MAIN2;
    // CR 702.87a wrong engine: a sorcery-speed ability (level up) is offered
    // with objects on the stack.
    let empty = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
        || gx_state::mutant::on("sorcery-ability-ignores-the-stack");
    active == seat && main && empty
}

/// Whether ability `ab` of the permanent in `slot` meets its timing and
/// has a legal candidate for every target now (CR 602.5d, 601.2c through
/// 602.2b). A target-free ability with instant timing costs one compare.
pub(super) fn ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    if ab.effect.timing == Timing::Sorcery
        && !sorcery_now(cx.g, seat)
        && !super::costs::any_time(cx, (seat, slot), ab)
    {
        return false;
    }
    // CR 107.3a, 602.2b: a leg that compares with X needs an X some object pays with.
    if super::xcost::reads_x(ab) {
        let src = cx.g.regions().slots.get(usize::from(slot)).map_or(0, |s| {
            ObjRef {
                slot,
                incarnation: s.incarnation,
            }
            .to_u32()
        });
        if !super::xcost::ready(cx, (seat, slot, src), ab) {
            return false;
        }
    }
    if ab.effect.targets.is_empty() {
        return true;
    }
    // CR 700.2a: a modal ability needs some mode whose targets all have a candidate.
    if ab.effect.modes > 0 {
        let src = cx.g.regions().slots.get(usize::from(slot)).map_or(0, |s| {
            ObjRef {
                slot,
                incarnation: s.incarnation,
            }
            .to_u32()
        });
        return super::modes::any_viable(cx, (seat, src), ab);
    }
    // The ability is not on the stack yet: only "another" bars the source.
    let src = cx.g.regions().slots.get(usize::from(slot)).map_or(0, |s| {
        ObjRef {
            slot,
            incarnation: s.incarnation,
        }
        .to_u32()
    });
    // CR 115.3, 602.2b: "another target" is judged over the earlier choices.
    matches!(
        joint::all(
            cx,
            (ab.effect.targets, ab.effect.routine),
            u16::MAX,
            (seat, src)
        ),
        Ok(true)
    ) && x_ready(cx, (seat, slot, src), ab)
}

/// Whether an X-reading target of `ab` has a candidate at an X the activator
/// can pay (CR 107.3a, 601.2b, 601.2c, 602.2b): the least X that leaves every
/// such target a candidate, priced as the announcement would
/// ([`super::xcost::max`] pays by the same test). True when no target reads X.
fn x_ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, src): (u8, u16, u32),
    ab: &Ability<'_>,
) -> bool {
    let Ok(Some(least)) = least_of(cx, (seat, src), ab) else {
        return false;
    };
    // CR 606.6, 107.3k: a `-X` loyalty cost allows X up to the counters.
    if u32::from(least) > super::xcost::loyalty_cap(cx, (seat, slot), ab) {
        return false;
    }
    if least == 0 {
        return true;
    }
    let mut af = super::afford::Afford::new();
    super::xcost::pays_at(cx, (seat, slot), ab, least, &mut af).unwrap_or(false)
}

/// The least X its text allows ([`super::xcost::least`]) that leaves every target of `ab` that reads X a
/// candidate (CR 107.3a, 601.2c); `None` where no X does.
fn least_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, src): (u8, u32),
    ab: &Ability<'_>,
) -> Result<Option<u8>, StepError> {
    let from = super::xcost::least(ab);
    let spell = Spell {
        x: u8::from(super::xcost::announces(ab)),
        ..ab.effect
    };
    if !x::reads(cx.env.derive.prog, &spell) {
        return Ok(Some(from));
    }
    let at = (u16::MAX, seat, src);
    let first = x::first(cx, &spell, at, (false, false))?;
    if first.is_none_or(|x| x >= from) {
        return Ok(first);
    }
    let all = x::allowed(cx, &spell, at, u8::MAX)?;
    Ok((from..=u8::MAX).find(|&x| all.has(x.into())))
}

/// [`least_of`] ability `ab` of the object in `slot`, which is not begun.
pub(super) fn least_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> Result<Option<u8>, StepError> {
    let s = cx.g.regions().slots.get(usize::from(slot));
    let src = s.map_or(0, |s| {
        let incarnation = s.incarnation;
        ObjRef { slot, incarnation }.to_u32()
    });
    least_of(cx, (seat, src), ab)
}

/// The frame's ability stack object.
pub(in crate::control) fn stack_obj<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> ObjRef {
    ObjRef::from_u32(cx.read(f.at as usize + STACK_OBJ, 4) as u32)
}

/// Whether target `cursor` is still to be chosen; an "X target" run word's picks
/// follow its places (`picks::pending`, CR 601.2c, 107.3a).
pub(super) fn pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    let at = f.at as usize;
    let (i, n) = (cx.read(at + CURSOR, 1), cx.read(at + N_TGT, 1));
    picks::pending(cx, f, (i as usize, n as usize))
}

/// CR 601.2c, 602.2b: whether the target at the cursor, an "up to" one with nothing left to
/// choose, was passed unasked: it and the rest of its word stay unchosen, as `DONE` leaves them.
/// A target that must be chosen is asked without a listing. The cast's twin is
/// `cast::modes::targets_stage`.
pub(super) fn pass_empty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Result<bool, StepError> {
    let i = cx.read(f.at as usize + CURSOR, 1) as usize;
    let me = stack_obj(cx, f).slot;
    let up_to = i >= ab.effect.targets.len() || upto::optional(upto::mask_of(cx, me), i);
    if !up_to || !upto::only_done(|sink| enumerate(cx, f, DecisionKind::Choose, sink))? {
        return Ok(false);
    }
    resume(cx, f, upto::DONE).map(|()| true)
}

/// Whether the target at the cursor was chosen at random, unasked, as the ability is activated
/// (CR 602.2b, 601.2c).
fn drawn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, ab): (u8, &Ability<'_>),
) -> Result<bool, StepError> {
    let i = cx.read(f.at as usize + CURSOR, 1) as usize;
    if !crate::control::trigger::chooser::at_random(cx.env.derive.prog, (ab.effect.routine, i)) {
        return Ok(false);
    }
    let list = |cx: &mut Ctx<'_, '_, J, L, G, C>, sink: &mut Sink| offered(cx, f, sink);
    crate::control::trigger::chooser::draw(cx, seat, list, |cx, code| resume(cx, f, code))?;
    Ok(true)
}

/// Asks for the target at the cursor who is to choose it (CR 602.2b, 601.2c; [`chooser`]); one chosen
/// at random asks nobody.
pub(super) fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, ab): (u8, &Ability<'_>),
) -> Result<Flow, StepError> {
    if drawn(cx, f, (seat, ab))? {
        return Ok(Flow::Continue);
    }
    let by = match place(cx, f) {
        Some(at) => chooser::asked(cx, at, seat)?,
        None => seat,
    };
    Ok(crate::control::cast::ask(by))
}

/// The target at the frame's cursor, where a player other than the activator chooses it.
#[inline(always)]
fn place<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<chooser::Place> {
    if chooser::any(cx.env.derive.prog) {
        return at_cursor(cx, f);
    }
    None
}

/// [`place`] in a game with a card whose target another player chooses.
#[cold]
#[inline(never)]
fn at_cursor<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<chooser::Place> {
    let ab = super::frame_ability(cx, f)?;
    let i = cx.read(f.at as usize + CURSOR, 1) as usize;
    chooser::place(cx.env.derive.prog, &ab.effect, stack_obj(cx, f), i)
}

/// The target decision's list: every legal candidate for the target at
/// the cursor, ascending (seats, then slots + 16), never the ability itself
/// (CR 115.5); the source only when the filter says "another". A view-pool
/// capacity stall is returned, so `step` counts it (D5).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if kind != DecisionKind::Choose || f.pc != super::stage::TARGETS {
        return Ok(());
    }
    if let Some(r) = picks::enumerate(cx, f, kind, sink) {
        return r;
    }
    if let Some(at) = place(cx, f)
        && let Some(seats) = name_from(cx, f, at)?
    {
        crate::control::trigger::chooser::list(seats, sink);
        return Ok(());
    }
    offered(cx, f, sink)
}

/// The seats the activator may name to choose the target at `at`, while it is to name one.
fn name_from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    at: chooser::Place,
) -> Result<Option<u8>, StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    chooser::name_from(cx, at, seat, |cx, sink| offered(cx, f, sink))
}

/// Every legal candidate for the target at the cursor of `f`.
fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let (src, seat) = (
        ObjRef::from_u32(cx.read(at + OBJ, 4) as u32),
        cx.read(at + SEAT, 1) as u8,
    );
    let i = cx.read(at + CURSOR, 1) as usize;
    let Some(ab) = super::frame_ability(cx, f) else {
        return Ok(());
    };
    let me = stack_obj(cx, f).slot;
    let by_source = (seat, src.to_u32());
    let ts = (ab.effect.targets, i);
    // CR 601.2c, 602.2b, 107.3a: a word X bounds takes no `DONE` below X and
    // no target at X.
    let bound = count::bound(cx, ab.effect.routine, at, i);
    if bound != count::Bound::Below && !upto::offer_done(cx, me, i, sink)? {
        return Ok(());
    }
    let o = stack_obj(cx, f);
    if bound == count::Bound::Capped || count::read_capped(cx, &ab.effect, (o, seat, true), i)? {
        return Ok(());
    }
    if costs::reduce::by_target(&ab) && i == 0 {
        return priced::offer(cx, f, (seat, src), &ab, sink);
    }
    listed(cx, ts, (me, true), by_source, |c| {
        sink.push(code(class::CHOOSE, c));
        true
    })
}

/// Answers a target decision: the chosen target is checked, written to
/// the stack object by `StackWord`, and the cursor moves on (CR 601.2c,
/// 602.2b).
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if f.pc != super::stage::TARGETS {
        return Err(StepError::OutOfRange);
    }
    if let Some(r) = picks::resume(cx, f, action) {
        return r;
    }
    let chosen_by = place(cx, f);
    if let Some(at) = chosen_by
        && let Some(seats) = name_from(cx, f, at)?
    {
        return chooser::answer(cx, at, seats, action);
    }
    // CR 601.2c: `DONE` leaves an "up to" target unchosen.
    if class_of(action) != class::CHOOSE {
        return upto::answer_done(cx, f.at as usize, STACK_OBJ, action);
    }
    let at = f.at as usize;
    let (src, seat) = (
        ObjRef::from_u32(cx.read(at + OBJ, 4) as u32),
        cx.read(at + SEAT, 1) as u8,
    );
    let (i, n) = (cx.read(at + CURSOR, 1) as u8, cx.read(at + N_TGT, 1) as u8);
    let a = arg_of(action);
    let me = stack_obj(cx, f).slot;
    let v = candidates::answered(cx, a, me)?;
    let ab = super::frame_ability(cx, f).ok_or(StepError::OutOfRange)?;
    let spec = ab
        .effect
        .targets
        .get(usize::from(i))
        .copied()
        .ok_or(StepError::OutOfRange)?;
    let o = stack_obj(cx, f);
    if count::bound(cx, ab.effect.routine, at, usize::from(i)) == count::Bound::Capped
        || count::read_capped(cx, &ab.effect, (o, seat, true), usize::from(i))?
    {
        return Err(StepError::OutOfRange);
    }
    let colours = target::source_colours(cx, src.to_u32())?;
    // CR 115.3, 601.2c: a spec that reads the earlier targets, the opponent named or what is linked to
    // the ability (CR 607.5) reads them off the stack object.
    let named = spec.filter.needs & (needs::TARGETS | needs::EVENT_PLAYER) != 0;
    let q = if named || spec.filter.reads_linked() {
        o.to_u32()
    } else {
        src.to_u32()
    };
    if !target::legal_from(cx, &spec, v, (seat, src.to_u32()), colours, q)?
        || upto::repeats(cx, o, v, usize::from(i))
        || !super::super::cast::candidates::total::within_cap(
            cx,
            o,
            ab.effect.routine,
            Some((usize::from(i), v)),
        )?
        || (i == 0 && costs::reduce::by_target(&ab) && !priced::takes(cx, f, (seat, src), &ab, v)?)
    {
        return Err(StepError::OutOfRange);
    }
    let n = crate::control::cast::run::whole(cx, (o, Some(&ab.effect), true), Some(at), n)?;
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(v)
        .with_c(stack_word::c(stack_word::TARGETS, i, n));
    cx.emit_with(&ev, &[])?;
    if let Some(at) = chosen_by {
        chooser::chosen(cx, at)?;
    }
    // CR 700.2c: a modal ability's cursor skips the targets of modes not chosen.
    let next = if ab.effect.modes > 0 {
        super::modes::next(cx, &ab, o, usize::from(i) + 1).unwrap_or(usize::from(n))
    } else {
        usize::from(i) + 1
    };
    cx.set(at + CURSOR, 1, next as u64)
}

/// CR 602.2: the frame at `at` keeps the ability `o` on the stack, one with no target too, when a trigger
/// may hear that it was activated.
pub(super) fn keep_for_triggers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    o: ObjRef,
) -> Result<(), StepError> {
    if cx.env.derive.prog.rare() & gx_prog::rare::ACTIVATED == 0 {
        return Ok(());
    }
    cx.set(at + STACK_OBJ, 4, u64::from(o.to_u32()))
}

/// CR 602.2b, 700.13: the ability is activated; with its targets it may be a crime.
pub(super) fn on_commit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<(), StepError> {
    let raw = cx.read(f.at as usize + STACK_OBJ, 4) as u32;
    if raw != 0 {
        crate::trigger::becomes_target::committed(cx, ObjRef::from_u32(raw), seat)?;
        // CR 602.2: heard once the costs are paid. Costs one bit test while nothing hears it.
        if cx.env.derive.prog.rare() & gx_prog::rare::ACTIVATED != 0 {
            let does = |ab: Ability<'_>| {
                ab.costs
                    .iter()
                    .any(|l| l.part().does == gx_prog::part::Does::Loyalty)
            };
            let sort = match super::frame_ability(cx, f) {
                Some(ab) if does(ab) => gx_prog::spell::ability_sort::LOYALTY,
                Some(ab) => cx.env.derive.prog.ability_sort(ab.effect.routine),
                None => 0,
            };
            crate::trigger::activated::heard(cx, ObjRef::from_u32(raw), seat, sort)?;
        }
    }
    Ok(())
}
