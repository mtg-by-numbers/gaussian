//! `gx-core::control::activate`: Activate (CR 602, 605).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! The `Activate` frame uses the `Cast` frame's layout (05-cast-frame.toml):
//! `obj` is the source, `ability` the ability's index on its face, `flags`
//! bit [`flag::NO_STACK`] marks a mana ability. Whether an ability is a mana
//! ability is the compile-time bit of its program row
//! (`gx_prog::spell::Ability::mana`, set from `mana_bit`: no target, could
//! add mana, not loyalty, and no card moved to or from a library by its
//! cost or effect, CR 605.1a). Only those abilities:
//!
//! - are listed while a cost is being paid (the `Cast` frame's stage 6,
//!   CR 601.2g, 605.3a) as well as with priority (class `MANA`);
//! - skip the stack: the frame pays the cost and then runs the effect
//!   itself (CR 605.3b), with no undo mark of its own (inside a cast, the
//!   cast's mark covers it, CR 734.1);
//! - activated with priority, reset the pass counter (D17, CR 117.4), and
//!   the holder keeps priority.
//!
//! Every other ability is listed only with priority (class `ACTIVATE`,
//! CR 602.2) and uses the stack:
//!
//! | pc | stage | CR |
//! |---|---|---|
//! | 0 | propose: undo mark, `PushAbility` | 602.2a |
//! | 10 | announce: X ([`xcost`]), then each hybrid or Phyrexian symbol's payment ([`flex`]) | 602.2b, 601.2b |
//! | 2 | targets, one decision each | 602.2b, 601.2c |
//! | 5 | total: the cost into the cost plan | 602.2b, 601.2f |
//! | 9 | mana window, only when the pool does not pay the total ([`super::pay`]) | 602.2b, 601.2g, 605.3a |
//! | 7 | pay: mana from the pool, then `{T}` (else rollback) | 602.2b, 601.2h |
//! | 6 | costs, after pay: sacrifice, discard, life, a decision per chosen object | 602.2b, 601.2h |
//! | 8 | activated: close the mark, priority to the activator | 602.2b, 601.2i, 117.3c |
//!
//! A mana ability starts at stage 5 and runs its effect at stage 8 through
//! `exec`; a suspension keeps pc in `cursor` and batch count in `part` (W4-7).
//! Targeted abilities choose at stage 2 ([`targets`]); sorcery-only ones
//! (equip, 702.6a; Class level bars, 717.2a) list only at sorcery speed
//! (602.5d). Listed abilities are those pool or potential pays ([`afford`]).

use core::mem::offset_of;

use gx_prog::spell::Ability;
use gx_state::event::emit::{close_mark_logged, open_mark_logged};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal, MarkHandle};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, status};

use super::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::exec::{Context, Exec, ExecError, Routine, Work};
use crate::legal::Sink;
use gx_view::act_sets;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, ViewId};

mod afford;
mod bar;
mod class;
mod consts;
pub(crate) mod cost_only;
pub(super) mod costs;
mod flex;
mod hand;
mod identity;
mod listing;
mod mana_trigger;
mod pay;
mod plain;
mod potential;
mod sacrifice;
mod targets;
mod walk;
mod xcost;

use afford::Afford;
pub(crate) use bar::try_frame_bar;
pub use bar::{Bar, barred, frame_bar};
pub use consts::{flag, stage};
pub use costs::{ECHO_LINK, OBJECT_MARKS, UNEARTHED_LINK, clear_turn_marks};
pub use listing::{any_mana, any_mana_bar, list, list_paying, list_paying_bar};
pub(crate) use listing::{try_any_mana_bar, try_list};
pub use potential::proved::proved_yield;
pub(crate) use potential::{
    SlotMana, buckets, one_unit, potential_cells_only, slot_mana, try_potential,
    try_potential_into, try_potential_into_bar, try_potential_into_without, unmerge_unit, yield_of,
};
pub use potential::{
    potential, potential_except, potential_into, potential_into_bar, potential_into_except,
    potential_into_without,
};
pub use sacrifice::{first_sacrificing, list_paying_for};
pub(crate) use sacrifice::{
    try_first_sacrificing, try_list_paying_for, try_list_paying_for_tap_pay, try_lists,
};
use walk::walk;
pub(crate) use walk::{controlled, each, mana_mask, try_controlled};

const H: usize = FrameHeader::SIZE;
const OBJ: usize = offset_of!(CastFrame, obj);
/// The `ability` field holds the ability's routine id after [`prepare`]
/// (B-F23): every stage reads the ability it began with by that id, never
/// by its source's face or copy values (CR 113.7a, 602.2).
const ABILITY: usize = offset_of!(CastFrame, ability);
const FLAGS: usize = offset_of!(CastFrame, flags);
const SEAT: usize = offset_of!(CastFrame, seat);
const CURSOR: usize = offset_of!(CastFrame, cursor);
const PART: usize = offset_of!(CastFrame, part);
const MARK: usize = offset_of!(CastFrame, mark);
const PLAN: usize = offset_of!(CastFrame, plan);
/// The cost plan's `x` (05-cost-plan.toml): a mana ability's recorded X
/// rides here, since it has no stack object to write (CR 605.3b, 400.7j).
const X_AT: usize = super::cast::X_AT;

/// Activated abilities read per face (indices 0 to 7).
pub const MAX_ABILITIES: u8 = act_sets::MAX_ABILITIES;

/// Ops a mana ability's routine may hold: its suspended pc is one byte.
pub const MAX_MANA_OPS: usize = 255;

/// The action operand of ability `i` of the permanent in `slot`: the slot
/// in bits 8 to 23, the index in bits 0 to 7, so slot order then index
/// order is ascending (canonical order).
pub const fn operand(slot: u16, i: u8) -> u32 {
    (slot as u32) << 8 | i as u32
}

/// The (slot, index) of an action operand.
pub const fn split(arg: u32) -> (u16, u8) {
    ((arg >> 8) as u16, arg as u8)
}

/// Ability `i` of the permanent in `slot`, read from the face
/// [`chars::ability_face`] names: none face down (CR 708.2a), a copy's
/// copiable values (707.2, 613.2a), a transformed permanent's back
/// (712.6d). The caller has pulled `chars` (`each`, [`may_activate`]); with
/// no copy effect in the game only the store's slot is read.
pub(crate) fn ability_of<'p, G: EmitStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &'p dyn gx_view::derive::Program,
    slot: u16,
    i: u8,
) -> Option<Ability<'p>> {
    let (card, face) = plain::face_of(g, d, prog, slot)?;
    prog.ability(card, face, i)
}

/// Words in a slot bitset at the largest layout.
pub(crate) const SLOT_WORDS: usize = gx_state::store::n8::S.div_ceil(32);

/// Whether the permanent in `slot` may activate for `seat` (the test of
/// [`try_controlled`] for one slot). Propagates a `Chars` capacity stall (D5).
fn try_may_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    // An ability worked from a hand or a graveyard (CR 702.29, 702.84a).
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    if r.slots
        .get(slot as usize)
        .is_some_and(|s| hand::zone_of(s.zone, bf) != 0)
    {
        return hand::try_may_activate(cx, seat, slot);
    }
    let v = cx.d.view();
    let r = cx.g.regions();
    Ok(r.slots
        .get(slot as usize)
        .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT == 0)
        && chars::get(&v, slot as usize)
            .is_some_and(|e| e.controller() == seat && e.flags & ch_flag::LOST_ALL == 0))
}

/// The set bits of `set`, ascending.
pub(crate) fn bits(set: &[u32]) -> impl Iterator<Item = u16> + '_ {
    set.iter().enumerate().flat_map(|(k, &w)| {
        let mut m = w;
        core::iter::from_fn(move || {
            if m == 0 {
                return None;
            }
            let b = m.trailing_zeros() as usize;
            m &= m - 1;
            Some((32 * k + b) as u16)
        })
    })
}

/// Whether `seat` may activate ability `i` of the permanent in `slot` now:
/// `seat` controls it on the battlefield, phased in and with its abilities
/// (CR 602.2, 702.26b, 613.1f), `{T}` finds it untapped (602.5a), the pool
/// pays its mana cost (602.2b), it has no target (not built), and while
/// `paying` only a mana ability (CR 605.3a).
pub fn activatable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    i: u8,
    paying: bool,
) -> bool {
    try_activatable(cx, seat, slot, i, paying).unwrap_or(false)
}

/// Fallible [`activatable`]: propagates view-pool capacity stalls (D5).
pub(crate) fn try_activatable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    i: u8,
    paying: bool,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    // `try_may_activate` pulls `chars` first, which `ability_of` reads.
    if !try_may_activate(cx, seat, slot)? {
        return Ok(false);
    }
    let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
        return Ok(false);
    };
    try_ready(cx, seat, slot, &ab, paying)
}

/// Whether ability `ab` of the permanent in `slot`, which [`try_controlled`]
/// or [`try_may_activate`] admitted for `seat`, may be activated now (see
/// [`try_activatable`]).
#[inline]
pub(crate) fn try_ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    paying: bool,
) -> Result<bool, StepError> {
    try_ready_in(cx, seat, slot, ab, paying, &mut Afford::new())
}

/// [`try_ready`] with the listing's [`Afford`], so one potential serves every
/// ability the pool alone does not pay (CR 602.2b, 601.2g, 605.3a).
#[inline]
fn try_ready_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    paying: bool,
    af: &mut Afford,
) -> Result<bool, StepError> {
    if paying && (!ab.mana || costs::instant_only(ab)) {
        return Ok(false);
    }
    if !class::ready(cx, seat, slot, ab.effect.routine) {
        return Ok(false);
    }
    if !identity::identity_ok(cx.g, seat, ab.identity) {
        return Ok(false);
    }
    // CR 602.2b, 601.2g: a cost the listing's cached full potential cannot
    // pay is ruled out before its target search (see `afford::ruled_out_cached`).
    if afford::ruled_out_cached(cx.env.restricted_mana, ab, af) {
        return Ok(false);
    }
    // Zone and `{T}` tests precede the target search: all only read (the search
    // pulls `chars`, fresh in a listing), so the order moves no answer or counter.
    let r = cx.g.regions();
    let Some(s) = r.slots.get(slot as usize) else {
        return Ok(false);
    };
    // A hand or graveyard ability is read from there, any other from the battlefield.
    if !hand::zone_ok(ab.zone, s.zone, zone::battlefield(r.n)) {
        return Ok(false);
    }
    if ab.tap && !pay::can_tap(cx, slot) {
        return Ok(false);
    }
    // CR 602.5d, 702.6a: timing; 601.2c/602.2b: a candidate per target.
    if (ab.effect.timing != gx_prog::spell::Timing::Instant || !ab.effect.targets.is_empty())
        && (afford::ruled_out_first(cx, seat, ab, af) || !targets::ready(cx, seat, slot, ab))
    {
        return Ok(false);
    }
    // CR 602.2b, 118.3: every other cost part can be paid.
    if !ab.costs.is_empty() && !costs::payable(cx, seat, slot, ab) {
        return Ok(false);
    }
    // CR 602.2b, 118.13: some payment of its hybrid and Phyrexian symbols.
    if flex::any(ab) {
        return flex::pays(cx, seat, slot, ab, af);
    }
    afford::pays(cx, seat, slot, ab, af)
}

/// The ability an `Activate` frame began with, by the routine id
/// [`prepare`] stored: one program read, whatever became of its source.
pub(super) fn frame_ability<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
) -> Option<Ability<'p>> {
    let routine = cx.read(f.at as usize + ABILITY, 2) as u16;
    // A frame that pays a cost an instruction makes (CR 118.1): the pay family's.
    if cx.read(f.at as usize + FLAGS, 1) as u8 & flag::COST_ONLY != 0 {
        return cost_only::ability(cx, f);
    }
    cx.env.derive.prog.ability_by_routine(routine)
}

/// An `Activate` frame's decision list: a target (stage 2) or an object
/// for a cost part (stage 6). A view-pool capacity stall is returned, so
/// `step` counts it (D5).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: super::DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if f.pc == stage::MANA && kind == super::DecisionKind::Choose {
        return super::pay::window(cx, f, sink);
    }
    if f.pc == stage::ANNOUNCE {
        if kind == super::DecisionKind::Choose
            && let Some(ab) = frame_ability(cx, f)
        {
            if xcost::pending(cx, f, &ab) {
                return xcost::list(cx, f, &ab, sink);
            }
            let seat = cx.read(f.at as usize + SEAT, 1) as u8;
            return flex::list(cx, f, seat, &ab, sink);
        }
    } else if f.pc != stage::COSTS && f.pc != stage::MANA {
        targets::enumerate(cx, f, kind, sink)?;
    } else if f.pc == stage::COSTS
        && kind == super::DecisionKind::Choose
        && let Some(ab) = frame_ability(cx, f)
    {
        costs::enumerate(cx, f, &ab, sink)?;
    }
    Ok(())
}

/// Answers an `Activate` frame's decision (see [`enumerate`]).
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if f.pc == stage::MANA {
        return super::pay::answer(cx, f, action);
    }
    if f.pc != stage::COSTS && f.pc != stage::ANNOUNCE {
        return targets::resume(cx, f, action);
    }
    let ab = frame_ability(cx, f).ok_or(StepError::OutOfRange)?;
    if f.pc == stage::ANNOUNCE {
        if xcost::pending(cx, f, &ab) {
            return xcost::answer(cx, f, &ab, action);
        }
        let seat = cx.read(f.at as usize + SEAT, 1) as u8;
        return flex::answer(cx, f, seat, &ab, action);
    }
    costs::resume(cx, f, &ab, action)
}

/// Starts activating ability `i` of the permanent in `slot` for `seat`
/// (CR 602.2, 605.3): a mana ability's frame starts at the total with no
/// mark; any other opens the undo mark first, then pushes at stage 0. The
/// ability must be one [`list`] offers ([`prepare`], then [`open`]).
pub fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    i: u8,
) -> Result<(), StepError> {
    let r = prepare(cx, seat, slot, i)?;
    open(cx, r)
}

/// An activation [`prepare`] accepted: what [`open`] writes.
#[derive(Clone, Copy, Debug)]
pub struct Ready {
    body: [u8; CastFrame::SIZE - H],
    mana: bool,
    /// A mana ability with cost parts ([`flag::MARKED`]).
    parts: bool,
}

/// [`begin`]'s checks, writing nothing: every refusal of [`begin`] that is
/// not a capacity one happens here (REVIEW-main-c078104 F11).
pub fn prepare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    i: u8,
) -> Result<Ready, StepError> {
    let prog = cx.env.derive.prog;
    cx.pull(ViewId::Chars)?;
    if !try_may_activate(cx, seat, slot)? {
        return Err(StepError::OutOfRange);
    }
    let ab = ability_of(cx.g, &*cx.d, prog, slot, i).ok_or(StepError::OutOfRange)?;
    if !try_ready(cx, seat, slot, &ab, false)? {
        return Err(StepError::OutOfRange);
    }
    let inc =
        cx.g.regions()
            .slots
            .get(slot as usize)
            .map(|s| s.incarnation)
            .ok_or(StepError::OutOfRange)?;
    let mut body = [0u8; CastFrame::SIZE - H];
    let src = ObjRef {
        slot,
        incarnation: inc,
    };
    put(&mut body, OBJ - H, &src.to_u32().to_le_bytes());
    put(&mut body, ABILITY - H, &ab.effect.routine.to_le_bytes());
    put(&mut body, SEAT - H, &[seat]);
    Ok(Ready {
        body,
        mana: ab.mana,
        parts: !ab.costs.is_empty(),
    })
}

/// [`begin`]'s writes: the frame (a mana ability's with no mark), else the
/// undo mark, then the frame. Its only refusals are capacity ones.
pub fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    r: Ready,
) -> Result<(), StepError> {
    let mut body = r.body;
    if r.mana && !r.parts {
        put(&mut body, FLAGS - H, &[flag::NO_STACK]);
        cx.push(FrameKind::Activate, stage::TOTAL, &body)?;
        return Ok(());
    }
    let h = open_mark_logged::<J, L, G>(cx.g, cx.log).map_err(StepError::Stall)?;
    put(&mut body, MARK - H, &h.0.to_le_bytes());
    let (fl, pc) = if r.mana {
        (flag::NO_STACK | flag::MARKED, stage::TOTAL)
    } else {
        (0, stage::PROPOSE)
    };
    put(&mut body, FLAGS - H, &[fl]);
    // A refused push rolls the mark back, so no error path leaves it open
    // (D6; REVIEW-main-1b83484 F2, as `cast::begin`).
    if let Err(e) = cx.push(FrameKind::Activate, pc, &body) {
        crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
        return Err(e);
    }
    Ok(())
}

fn put(body: &mut [u8], at: usize, v: &[u8]) {
    if let Some(b) = body.get_mut(at..at + v.len()) {
        b.copy_from_slice(v);
    }
}

/// Rolls an activation back to its mark (CR 602.2, 734.1); a mana
/// ability with no cost part just pops, since it fails before it writes
/// (`pay` tests `{T}` and the pool first, and the pool pays all or nothing).
fn abandon<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    no_stack: bool,
) -> Result<Flow, StepError> {
    if no_stack && !marked(cx, f) {
        cx.pop()?;
        return Ok(Flow::Continue);
    }
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    Ok(Flow::Continue)
}

/// Whether an `Activate` frame pays under an undo mark: every stack
/// ability's, and a mana ability's with cost parts ([`flag::MARKED`]).
fn marked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    flag::marked(cx.read(f.at as usize + FLAGS, 1) as u8)
}

/// The `Activate` frame's handler: runs the stage in its pc.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let no_stack = cx.read(at + FLAGS, 1) as u8 & flag::NO_STACK != 0;
    let src = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    let live = gx_state::store::resolve(cx.g.regions().slots, src).is_some();
    // CR 113.7a: once activated, the ability exists apart from its source,
    // so only the proposal needs it (a sacrifice cost moves it, 602.2b).
    // CR 800.4a: a left seat's unmarked mana ability runs no further (#375).
    let gone = no_stack && (cx.live_mask() >> seat.min(7)) & 1 == 0 && !marked(cx, f);
    let Some(ab) = frame_ability(cx, f).filter(|_| !gone && (live || f.pc > stage::PROPOSE)) else {
        return abandon(cx, f, no_stack);
    };
    match f.pc {
        stage::PROPOSE => {
            let o = propose(cx, seat, src, &ab)?;
            let n = ab.effect.targets.len().min(8);
            // The targets stage keeps the ability's own stack object in this
            // word, and so does a cost leg that records a number on it
            // (CR 400.7j). An ability with neither writes it never, as before.
            // CR 601.2b: the symbols are announced before the targets; an
            // announced frame moves on to `TARGETS`, which passes a frame
            // with none to `TOTAL`.
            let first = if flex::any(&ab) || xcost::announces(&ab) {
                stage::ANNOUNCE
            } else {
                stage::TARGETS
            };
            if n == 0 && !costs::records_x(&ab) {
                let next = if first == stage::ANNOUNCE {
                    first
                } else {
                    stage::TOTAL
                };
                return cx.set_pc(f.at, next).map(|()| Flow::Continue);
            }
            cx.set(at + targets::STACK_OBJ, 4, u64::from(o.to_u32()))?;
            cx.set(at + offset_of!(CastFrame, n_tgt), 1, n as u64)?;
            cx.set_pc(f.at, first).map(|()| Flow::Continue)
        }
        stage::ANNOUNCE if xcost::pending(cx, f, &ab) || flex::pending(cx, f, &ab).is_some() => {
            Ok(Flow::Decide(super::Ask {
                seat,
                answerer: seat,
                kind: super::DecisionKind::Choose,
            }))
        }
        stage::ANNOUNCE => cx.set_pc(f.at, stage::TARGETS).map(|()| Flow::Continue),
        stage::TARGETS if targets::pending(cx, f) => Ok(Flow::Decide(super::Ask {
            seat,
            answerer: seat,
            kind: super::DecisionKind::Choose,
        })),
        stage::TARGETS => cx.set_pc(f.at, stage::TOTAL).map(|()| Flow::Continue),
        stage::TOTAL => total(cx, f, seat, src.slot, &ab),
        stage::MANA => super::pay::open(cx, f, seat),
        stage::COSTS => {
            // Every cost leg reads `chars` (`costs::each`): pull once here so
            // a capacity stall is a counted stall before a leg runs, never a
            // leg that sees no candidate and abandons the activation with
            // `env.stalls == 0` (D5).
            cx.pull(ViewId::Chars)?;
            match costs::run(cx, f, src, &ab)? {
                costs::Paid::Done => cx.set_pc(f.at, stage::COMMIT).map(|()| Flow::Continue),
                costs::Paid::On(flow) => Ok(flow),
                costs::Paid::Fail => abandon(cx, f, no_stack),
            }
        }
        stage::PAY => {
            if !pay::pay(cx, f, seat, src, &ab)? {
                return abandon(cx, f, no_stack);
            }
            cx.set_pc(f.at, pay::after_pay(&ab))
                .map(|()| Flow::Continue)
        }
        stage::COMMIT if no_stack => effect(cx, f, seat, src, &ab),
        stage::COMMIT => commit(cx, f, seat),
        _ => Err(StepError::BadFrame(f.at)),
    }
}

/// 602.2b, 601.2f: the cost into the plan, then the mana window (601.2g)
/// for a non-mana ability whose total the pool does not pay, else straight
/// to pay. The total is locked here (601.2f): an activation that costs less
/// per permanent counts them now, once ([`costs::reduce`], 118.7). The
/// choice is made here, so an activation the pool pays writes the frame and
/// events it always did.
fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Flow, StepError> {
    let mut cost = costs::reduce::reduced_total(cx, seat, slot, ab)?;
    if flex::any(ab) {
        flex::total(cx, f, ab, &mut cost);
    }
    if xcost::count(ab) > 0 {
        xcost::total(cx, f, ab, &mut cost);
    }
    cx.set(f.at as usize + PLAN, 8, u64::from_le_bytes(cost))?;
    let next = if !ab.mana && !super::pay::pool_pays(cx, f, seat)? {
        stage::MANA
    } else {
        stage::PAY
    };
    cx.set_pc(f.at, next).map(|()| Flow::Continue)
}

/// 602.2a: the ability becomes a stack object on the lowest free slot,
/// controlled by the activator, naming its source and its routine.
fn propose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    src: ObjRef,
    ab: &Ability<'_>,
) -> Result<ObjRef, StepError> {
    let slot = {
        let r = cx.g.regions();
        gx_state::free_scan::first_set_from(r.free, 0, r.slots.len())
    };
    let slot = slot.ok_or(StepError::NoSlot)?;
    let b = cx.batch()?;
    let obj = ObjRef {
        slot: slot as u16,
        incarnation: 0,
    };
    let ev = Event::new(K::PushAbility, b)
        .with_seat(identity::stack_controller(cx.g, seat, src))
        .with_a(obj.to_u32())
        .with_b(src.to_u32())
        .with_c(u32::from(ab.effect.routine))
        // CR 602.2, 603.4: an activated ability, so Resolve skips the
        // trigger-only intervening-"if" recheck.
        .with_flags(gx_state::event::push_ability::ACTIVATED_FLAG);
    cx.emit_with(&ev, &[])
}

/// 605.3b: a mana ability's effect runs in the frame, from the op in
/// `cursor` past the `part` batches it emitted; then the frame pops and,
/// activated with priority, the pass counter resets (D17).
fn effect<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    src: ObjRef,
    ab: &Ability<'_>,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    // The op's pc in `cursor` and its batch count in `part`, one byte each:
    // a mana routine is at most 255 ops (`MAX_MANA_OPS`), a suspension past
    // 255 batches is refused (W4B-13, REVIEW-main F31).
    let (pc, iter) = (cx.read(at + CURSOR, 1) as u16, cx.read(at + PART, 1) as u16);
    if ab.effect.ops.len() > MAX_MANA_OPS {
        return Err(StepError::Exec(0));
    }
    // CR 106.12a: the pool before the routine runs is what its mana is
    // measured against, for the "tapped for mana" triggers below; with none
    // in the program `tap_for_mana` does nothing, so neither is read.
    let heard = ab.tap && cx.env.derive.prog.has_mana_trigger();
    let pool = heard.then(|| crate::mana::pool(cx.g, seat));
    // `ctx.active` is the active seat (CR 102.1), not the priority holder.
    let active = super::step::active(cx.g);
    let mut ctx = Context::seats(seat, active);
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::Source as usize) {
        *s = src.to_u32();
    }
    // CR 107.3a, 400.7j: `ctx.x` is the X the activation recorded, which for
    // a mana ability is the frame's cost plan `x` rather than a stack
    // object's `cast_x` (605.3b: a mana ability never becomes one).
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::X as usize) {
        *s = cx.read(at + X_AT, 2) as u32;
    }
    let rt = Routine {
        ops: ab.effect.ops,
        consts: ab.effect.consts,
    };
    let env = &mut *cx.env;
    let mut ex = Exec::new(
        ctx,
        Work {
            staged: &mut *env.staged,
            payload: &mut *env.staging,
            derive: gx_view::derive::PullCx {
                prog: env.derive.prog,
                work: gx_view::derive::Work::work(&mut env.derive.work),
            },
        },
    );
    ex.pc = pc;
    ex.iter = iter;
    let r = ex.run::<J, L, G, C>(cx.g, cx.d, cx.log, &mut *env.chance, &rt, 256);
    let (pc, iter) = (ex.pc, ex.iter);
    match r {
        Ok(_) => {}
        // A replacement choice (07): the `Replace` frame finishes the batch,
        // then the op restarts here past it. A mana routine reads only its
        // context, so no register is kept.
        Err(ExecError::Suspended { .. }) => {
            if pc > 255 || iter > 255 {
                return Err(StepError::Exec(pc));
            }
            cx.set(at + CURSOR, 1, u64::from(pc))?;
            cx.set(at + PART, 1, u64::from(iter))?;
            return Ok(Flow::Continue);
        }
        Err(e) => return crate::exec::choice::activate(cx, f, e, pc),
    }
    // CR 106.12a, 605.1b, 605.4a: a mana ability with `{T}` in its cost was
    // activated, so the controller's triggered mana abilities that hear the
    // mana it produced run now, before the payment this activation serves
    // continues.
    if let Some(pool) = pool {
        let produced = mana_trigger::produced(cx.g, seat, &pool);
        mana_trigger::tap_for_mana(cx, seat, src, produced)?;
    }
    // Every part is paid and the mana is added: the activation stands (CR
    // 605.3b), so a marked mana ability's mark closes.
    if marked(cx, f) {
        let h = MarkHandle(cx.read(at + MARK, 4) as u32);
        close_mark_logged::<J, L, G>(cx.g, cx.log, h)
            .map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
    }
    cx.pop()?;
    // D17, CR 117.4: an action resets the pass count; CR 117.5: the state
    // checks and trigger placement run before the holder gets priority
    // again, as after any action (REVIEW-main F9: `LOOP_DONE` clears).
    if let Some(p) = cx.frame(f.below).filter(|p| p.kind == FrameKind::Priority) {
        let pa = p.at as usize;
        cx.set(pa + offset_of!(FramePriority, passes), 1, 0)?;
        cx.set(pa + offset_of!(FramePriority, flags), 1, 0)?;
    }
    Ok(Flow::Continue)
}

/// 602.2b, 601.2i: commit activation, close mark, pop frame, give priority.
fn commit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Flow, StepError> {
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    close_mark_logged::<J, L, G>(cx.g, cx.log, h)
        .map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
    targets::on_commit(cx, f, seat)?;
    cx.pop()?;
    if let Some(p) = cx.frame(f.below).filter(|p| p.kind == FrameKind::Priority) {
        let pa = p.at as usize;
        cx.set(pa + offset_of!(FramePriority, passes), 1, 0)?;
        cx.set(pa + offset_of!(FramePriority, flags), 1, 0)?;
    }
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::PriorityTo, b).with_seat(seat), &[])?;
    Ok(Flow::Continue)
}
