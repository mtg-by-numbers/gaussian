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
//! | 2 | targets, one decision each | 602.2b, 601.2c |
//! | 5 | total: the cost into the cost plan | 602.2b, 601.2f |
//! | 9 | mana window, only when the pool does not pay the total ([`super::pay`]) | 602.2b, 601.2g, 605.3a |
//! | 7 | pay: mana from the pool, then `{T}` (else rollback) | 602.2b, 601.2h |
//! | 6 | costs, after pay: sacrifice, discard, life, a decision per chosen object | 602.2b, 601.2h |
//! | 8 | activated: close the mark, priority to the activator | 602.2b, 601.2i, 117.3c |
//!
//! A mana ability starts at stage 5 and runs its effect at stage 8 through
//! `exec`; a suspension keeps the op's pc in `cursor` and its batch count in
//! `part`, so the op restarts past them (W4-7). An ability with targets
//! chooses them at stage 2 after `PushAbility` ([`targets`]); one whose
//! effect has sorcery timing (equip, 702.6a) is listed only when its
//! controller could cast a sorcery (602.5d). Not built yet: loyalty (606),
//! other activation restrictions (602.5). A listed ability is one the pool or
//! the seat's potential pays ([`afford`]).

use core::mem::offset_of;

use gx_prog::spell::Ability;
use gx_state::event::{EmitStore, Event, EventKind as K, close_mark, open_mark, rollback};
use gx_state::journal::{FullLog, Journal, MarkHandle};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, status};

use super::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::act;
use crate::exec::{Context, Exec, ExecError, Routine, Work};
use crate::legal::{Sink, code};
use crate::mana;
use gx_view::act_sets;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, ViewId};

mod afford;
mod bar;
mod consts;
mod cost_only;
mod costs;
mod hand;
mod identity;
mod potential;
mod sacrifice;
mod targets;
mod walk;

use afford::Afford;
pub use bar::{Bar, barred, frame_bar};
pub use consts::{flag, stage};
pub(crate) use potential::{one_unit, yield_of};
pub use potential::{
    potential, potential_except, potential_into, potential_into_bar, potential_into_except,
    potential_into_without,
};
pub use sacrifice::{first_sacrificing, list_paying_for};
use walk::walk;
pub(crate) use walk::{controlled, each, mana_mask};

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
    let s = g.regions().slots.get(slot as usize).copied()?;
    let v = d.view();
    // A card in a hand has no copy value: its own card and face (113.6b).
    let hand = hand::in_hand(s.zone, zone::battlefield(g.regions().n));
    let copies = chars::copies(v.ce_orders) && !hand;
    let (card, face) = chars::ability_face(copies, &s, v.chars, slot.into())?;
    prog.ability(card, face, i)
}

/// Words in a slot bitset at the largest layout.
pub(crate) const SLOT_WORDS: usize = gx_state::store::n8::S.div_ceil(32);

/// Whether the permanent in `slot` may activate for `seat` (the test of
/// [`controlled`] for one slot).
fn may_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    if cx.pull(ViewId::Chars).is_err() {
        return false;
    }
    // An ability worked from a hand (CR 702.29): the cycling family's.
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    if r.slots
        .get(slot as usize)
        .is_some_and(|s| hand::in_hand(s.zone, bf))
    {
        return hand::may_activate(cx, seat, slot);
    }
    let v = cx.d.view();
    let r = cx.g.regions();
    r.slots
        .get(slot as usize)
        .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT == 0)
        && chars::get(&v, slot as usize)
            .is_some_and(|e| e.controller() == seat && e.flags & ch_flag::LOST_ALL == 0)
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

/// Whether the permanent in `slot` can pay a `{T}` cost: it is untapped
/// (602.5a), and a creature is not summoning sick unless it has haste (CR
/// 302.6, 702.10c). Only a sick permanent pulls `chars`.
fn can_tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let Some(st) = cx.g.regions().slots.get(slot as usize).map(|s| s.status) else {
        return false;
    };
    if st & status::TAPPED != 0 {
        return false;
    }
    if st & status::SICK == 0 {
        return true;
    }
    let _ = cx.pull(gx_view::derive::ViewId::Chars);
    let v = cx.d.view();
    gx_view::chars::get(&v, slot as usize).is_none_or(|e| {
        gx_view::chars::types(&e) & super::combat::ty::CREATURE == 0
            || gx_view::chars::has(&e, gx_view::chars::kw::HASTE)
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
    let prog = cx.env.derive.prog;
    // `may_activate` pulls `chars` first, which `ability_of` reads.
    may_activate(cx, seat, slot)
        && ability_of(cx.g, &*cx.d, prog, slot, i)
            .is_some_and(|ab| ready(cx, seat, slot, &ab, paying))
}

/// Whether ability `ab` of the permanent in `slot`, which [`controlled`]
/// or [`may_activate`] admitted for `seat`, may be activated now (see
/// [`activatable`]).
pub(crate) fn ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    paying: bool,
) -> bool {
    ready_in(cx, seat, slot, ab, paying, &mut Afford::new())
}

/// [`ready`] with the listing's [`Afford`], so one potential serves every
/// ability the pool alone does not pay (CR 602.2b, 601.2g, 605.3a).
fn ready_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    paying: bool,
    af: &mut Afford,
) -> bool {
    if paying && !ab.mana {
        return false;
    }
    // CR 903.4, 903.4f: a mana ability limited to the commander's identity.
    if !identity::identity_ok(cx.g, seat, ab.identity) {
        return false;
    }
    // CR 602.5d, 702.6a: timing; CR 601.2c through 602.2b: a candidate
    // for every target.
    if (ab.effect.timing != gx_prog::spell::Timing::Instant || !ab.effect.targets.is_empty())
        && !targets::ready(cx, seat, slot, ab)
    {
        return false;
    }
    let r = cx.g.regions();
    let Some(s) = r.slots.get(slot as usize) else {
        return false;
    };
    // A hand ability is read from a hand, any other from the battlefield.
    if (ab.zone != 0) != hand::in_hand(s.zone, zone::battlefield(r.n)) {
        return false;
    }
    if ab.tap && !can_tap(cx, slot) {
        return false;
    }
    // CR 602.2b, 118.3: every other cost part can be paid.
    if !ab.costs.is_empty() && !costs::payable(cx, seat, slot, ab) {
        return false;
    }
    afford::pays(cx, seat, slot, ab, af)
}

/// Appends `seat`'s activations of class `cls` (`class::MANA` for mana
/// abilities, `class::ACTIVATE` for the rest; `paying` lists mana abilities
/// only, CR 605.3a) in slot, then index, order, decoding only the abilities
/// `act_sets::to_decode` names (B52).
pub fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cls: u8,
    sink: &mut Sink,
) {
    // Abilities worked from a hand (CR 702.29): merged with the
    // battlefield's by slot, so the list stays in canonical order.
    if cls == crate::legal::class::ACTIVATE && cx.env.derive.prog.has_hand_abilities() {
        let mut held = crate::legal::Held::new();
        if hand::collect(cx, seat, &mut held) {
            list_except(cx, seat, cls, Bar::NONE, Some(&mut held), sink);
            held.flush(u32::MAX, sink);
        } else {
            list_except(cx, seat, cls, Bar::NONE, None, sink);
            hand::list(cx, seat, sink);
        }
        return;
    }
    list_except(cx, seat, cls, Bar::NONE, None, sink);
}

/// [`list`] leaving out what `bar` bars.
fn list_except<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cls: u8,
    bar: Bar,
    mut held: Option<&mut crate::legal::Held>,
    sink: &mut Sink,
) {
    let mana_class = cls == crate::legal::class::MANA;
    let mut af = Afford::new();
    walk(cx, seat, mana_class, true, |cx, slot, mut want| {
        if let Some(h) = held.as_deref_mut()
            && !h.flush(code(cls, operand(slot, 0)), sink)
        {
            return false;
        }
        if bar.reserved == Some(slot) {
            return true;
        }
        let prog = cx.env.derive.prog;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            if ab.mana == mana_class
                && !bar.bars(slot, &ab)
                && ready_in(cx, seat, slot, &ab, false, &mut af)
                && !sink.push(code(cls, operand(slot, i)))
            {
                return false;
            }
        }
        true
    });
}

/// Appends the mana abilities `seat` may activate while paying (CR 601.2g,
/// 605.3a), as `class::MANA` codes.
pub fn list_paying<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    list_paying_bar(cx, seat, Bar::NONE, sink);
}

/// [`list_paying`] leaving out what `bar` bars.
pub fn list_paying_bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    sink: &mut Sink,
) {
    list_except(cx, seat, crate::legal::class::MANA, bar, None, sink);
}

/// Whether `seat` has a mana ability it may activate now.
pub fn any_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    any_mana_bar(cx, seat, Bar::NONE)
}

/// [`any_mana`] leaving out what `bar` bars.
pub fn any_mana_bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
) -> bool {
    let mut s = Sink::nth(0);
    list_paying_bar(cx, seat, bar, &mut s);
    s.count() > 0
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
/// for a cost part (stage 6).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: super::DecisionKind,
    sink: &mut Sink,
) {
    if f.pc == stage::MANA {
        if kind == super::DecisionKind::Choose {
            super::pay::window(cx, f, sink);
        }
        return;
    }
    if f.pc != stage::COSTS {
        return targets::enumerate(cx, f, kind, sink);
    }
    if kind == super::DecisionKind::Choose
        && let Some(ab) = frame_ability(cx, f)
    {
        costs::enumerate(cx, f, &ab, sink);
    }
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
    if f.pc != stage::COSTS {
        return targets::resume(cx, f, action);
    }
    let ab = frame_ability(cx, f).ok_or(StepError::OutOfRange)?;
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
    // `may_activate` pulls `chars` first, which `ability_of` reads.
    if !may_activate(cx, seat, slot) {
        return Err(StepError::OutOfRange);
    }
    let ab = ability_of(cx.g, &*cx.d, prog, slot, i).ok_or(StepError::OutOfRange)?;
    if !ready(cx, seat, slot, &ab, false) {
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
    let h = open_mark::<J, L, G>(cx.g, cx.log).map_err(StepError::Stall)?;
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
        rollback::<J, L, G>(cx.g, cx.d, cx.log, h, &mut [], &[])?;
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
    rollback::<J, L, G>(cx.g, cx.d, cx.log, h, &mut [], &[])?;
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
            if n == 0 {
                return cx.set_pc(f.at, stage::TOTAL).map(|()| Flow::Continue);
            }
            cx.set(at + targets::STACK_OBJ, 4, u64::from(o.to_u32()))?;
            cx.set(at + offset_of!(CastFrame, n_tgt), 1, n as u64)?;
            cx.set_pc(f.at, stage::TARGETS).map(|()| Flow::Continue)
        }
        stage::TARGETS if targets::pending(cx, f) => Ok(Flow::Decide(super::Ask {
            seat,
            answerer: seat,
            kind: super::DecisionKind::Choose,
        })),
        stage::TARGETS => cx.set_pc(f.at, stage::TOTAL).map(|()| Flow::Continue),
        stage::TOTAL => total(cx, f, seat, &ab),
        stage::MANA => super::pay::open(cx, f, seat),
        stage::COSTS => match costs::run(cx, f, src, &ab)? {
            costs::Paid::Done => cx.set_pc(f.at, stage::COMMIT).map(|()| Flow::Continue),
            costs::Paid::On(flow) => Ok(flow),
            costs::Paid::Fail => abandon(cx, f, no_stack),
        },
        stage::PAY => {
            if !pay(cx, f, seat, src, &ab)? {
                return abandon(cx, f, no_stack);
            }
            cx.set_pc(f.at, after_pay(&ab)).map(|()| Flow::Continue)
        }
        stage::COMMIT if no_stack => effect(cx, f, seat, src, &ab),
        stage::COMMIT => commit(cx, f, seat),
        _ => Err(StepError::BadFrame(f.at)),
    }
}

/// 602.2b, 601.2f: the cost into the plan, then the mana window (601.2g)
/// for a non-mana ability whose total the pool does not pay, else straight
/// to pay. The choice is made here, so an activation the pool pays writes
/// the frame and events it always did.
fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    ab: &Ability<'_>,
) -> Result<Flow, StepError> {
    cx.set(f.at as usize + PLAN, 8, u64::from_le_bytes(ab.cost))?;
    let next = if !ab.mana && !super::pay::pool_pays(cx, f, seat) {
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
        (0..r.slots.len()).find(|&i| zone::bit(r.free, i))
    };
    let slot = slot.ok_or(StepError::NoSlot)?;
    let b = cx.batch()?;
    let obj = ObjRef {
        slot: slot as u16,
        incarnation: 0,
    };
    let ev = Event::new(K::PushAbility, b)
        .with_seat(seat)
        .with_a(obj.to_u32())
        .with_b(src.to_u32())
        .with_c(u32::from(ab.effect.routine))
        // CR 602.2, 603.4: an activated ability, so Resolve skips the
        // trigger-only intervening-"if" recheck.
        .with_flags(gx_state::event::push_ability::ACTIVATED_FLAG);
    cx.emit_with(&ev, &[])
}

/// 601.2h, 602.2b: the locked mana from the pool, then `{T}`. `Ok(false)`
/// when a part cannot be paid.
fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    src: ObjRef,
    ab: &Ability<'_>,
) -> Result<bool, StepError> {
    if ab.tap && !can_tap(cx, src.slot) {
        return Ok(false);
    }
    let t = cx.read(f.at as usize + PLAN, 8).to_le_bytes();
    let admit = super::admit::admit(cx, f);
    if !mana::pay(cx, seat, &t, admit)? {
        return Ok(false);
    }
    if ab.tap {
        // `{T}` goes through `act` (D4, CR 603.2): tap replacements and
        // "becomes tapped" triggers see it. The frame moves to commit first,
        // so a tap suspended on a replacement choice resumes there (F17).
        cx.set_pc(f.at, after_pay(ab))?;
        let env = &mut *cx.env;
        let ev = [Event::tap(0, src.to_u32())];
        act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &ev, &[], &[])
            .map_err(|e| super::replace::step_error(e, f))?;
    }
    Ok(true)
}

/// The stage after the mana and `{T}`: the other cost parts, if any
/// (they come last, so `{T}` and the mana are paid while the source is
/// still there, CR 601.2h), else the commit.
fn after_pay(ab: &Ability<'_>) -> u16 {
    if ab.costs.is_empty() {
        stage::COMMIT
    } else {
        stage::COSTS
    }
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
    // `ctx.active` is the active seat (CR 102.1), not the priority holder.
    let active = super::step::active(cx.g);
    let mut ctx = Context::seats(seat, active);
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::Source as usize) {
        *s = src.to_u32();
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
    // Every part is paid and the mana is added: the activation stands (CR
    // 605.3b), so a marked mana ability's mark closes.
    if marked(cx, f) {
        let h = MarkHandle(cx.read(at + MARK, 4) as u32);
        close_mark(cx.g, h).map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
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

/// 602.2b, 601.2i: the ability is activated; the mark closes, the frame pops, and
/// the activator receives priority with the pass count reset (CR 117.3c).
fn commit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Flow, StepError> {
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    close_mark(cx.g, h).map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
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
