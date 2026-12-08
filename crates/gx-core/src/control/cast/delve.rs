//! `gx-core::control::cast::delve`: delve payment options in the mana window
//! (CR 702.66a, 702.66b, 601.2h).
//!
//! A face with a [`gx_prog::casting::flag::DELVE`] casting record lets its
//! caster exile cards from their graveyard instead of paying generic mana
//! (`{1}` per card exiled). It does not change the spell's mana value or pay
//! coloured or `{C}` pips.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#payment-order-6012h).

use gx_prog::spell::GENERIC;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};
use gx_view::repl_index;

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{PLAN, SlotWalk, convoke};
use crate::act::Acted;
use crate::legal::{Sink, class, class_of, code};

/// Bit 19 distinguishes a delve `CHOOSE` operand from a convoke/improvise one
/// (bits `0..=18`), keeping `convoke::list` followed by `delve::list` strictly
/// ascending in canonical order while [`convoke::decode`] still extracts
/// `(slot, GENERIC)`.
pub const BIT: u32 = 1 << 19;

/// Encodes `slot` as the 24-bit operand of a `CHOOSE` delve action (ascending
/// by slot, paying `GENERIC`).
pub const fn encode(slot: u16) -> u32 {
    BIT | ((slot as u32) << 3) | (GENERIC as u32)
}

/// Whether `action` (full action code or 24-bit operand) carries the delve bit.
pub const fn is_code(action: u32) -> bool {
    action & BIT != 0
}

/// Decodes a delve action operand (or full action code) into `slot`, or `None`
/// if malformed.
pub const fn decode(x: u32) -> Option<u16> {
    let arg = x & 0x00ff_ffff;
    if arg & BIT == 0 || arg >> 20 != 0 || (arg & 7) != GENERIC as u32 {
        return None;
    }
    Some(((arg & !BIT) >> 3) as u16)
}

/// Whether `(card, face)` has an active `DELVE` casting record.
#[inline]
pub(super) fn has_delve(prog: &dyn Program, card: u16, face: u8) -> bool {
    chars::casting_active(prog, card, face).any(|c| c.delve())
}

/// `(card, face)` of `f` if `f` is a face-up `Cast` frame whose active casting
/// records include `DELVE`; `None` otherwise.
#[inline]
pub(crate) fn delve_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(u16, u8)> {
    let (card, face) = convoke::frame_card(cx, f)?;
    has_delve(cx.env.derive.prog, card, face).then_some((card, face))
}

fn pull_zone_repl<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    let env = &mut *cx.env;
    let idx = repl_index::pull(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work)
        .map_err(super::super::derive_error)?;
    Ok(idx.kinds() & EventKind::ZoneMove.mask() != 0)
}

/// Whether a `class::CANT` replacement blocks exiling `slot` (CR 101.2,
/// 614.17c, 702.66a). Expects `Chars` and `ReplIndex` to be current.
fn exile_prohibited<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let (inc, n) = {
        let r = cx.g.regions();
        let Some(s) = r.slots.get(usize::from(slot)) else {
            return false;
        };
        (s.incarnation, r.n)
    };
    let Ok(idx) = repl_index::read(&*cx.d) else {
        return false;
    };
    if idx.kinds() & EventKind::ZoneMove.mask() == 0 {
        return false;
    }
    let obj = ObjRef {
        slot,
        incarnation: inc,
    };
    let ch = cx.d.view();
    let ev = Event::zone_move(
        0,
        obj.to_u32(),
        pack_dest(zone::exile(n), Pos::Top),
        Cause::Exile,
    );
    let cand = crate::replace::probe(
        cx.g,
        cx.env.derive.prog,
        &idx,
        &ch,
        &ev,
        &repl_index::EMPTY,
        &[],
    );
    !repl_index::is_empty(&cand) && crate::replace::narrow(&idx, &cand).1
}

/// Visits eligible card slots (never tokens or copies, CR 111.7) in `seat`'s
/// graveyard in ascending slot order, excluding `skip` and any card blocked by
/// a `CANT` exile replacement. Stops early when `f` returns `false`.
fn visit_yard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    skip: Option<u16>,
    mut f: impl FnMut(u16) -> bool,
) -> Result<(), StepError> {
    let check_exile = pull_zone_repl(cx)?;
    if check_exile {
        cx.pull(ViewId::Chars)?;
    }
    let mut walk = SlotWalk::empty();
    {
        let r = cx.g.regions();
        let gy = zone::graveyard(usize::from(seat));
        for &si in zone::segment(r.order, r.zones, r.index, gy) {
            if skip == Some(si) {
                continue;
            }
            if r.slots
                .get(usize::from(si))
                .is_some_and(|s| s.status & (status::TOKEN | status::COPY) == 0)
            {
                walk.insert(si);
            }
        }
    }
    while let Some(slot) = walk.pop() {
        if check_exile && exile_prohibited(cx, slot) {
            continue;
        }
        if !f(slot) {
            break;
        }
    }
    Ok(())
}

/// Whether the payment window has at least one legal delve action for `seat`
/// on frame `f` (CR 702.66a).
#[inline]
pub(crate) fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    if delve_face(cx, f).is_none() {
        return Ok(false);
    }
    any_slow(cx, f, seat)
}

#[cold]
#[inline(never)]
fn any_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    if cx.read(f.at as usize + PLAN, 8).to_le_bytes()[GENERIC] == 0 {
        return Ok(false);
    }
    let mut found = false;
    visit_yard(cx, seat, None, |_| {
        found = true;
        false
    })?;
    Ok(found)
}

/// Appends `seat`'s legal delve actions for frame `f` to `sink`, ascending by
/// slot (CR 702.66a).
#[inline]
pub(crate) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if delve_face(cx, f).is_none() {
        return Ok(());
    }
    list_slow(cx, f, seat, sink)
}

#[cold]
#[inline(never)]
fn list_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if cx.read(f.at as usize + PLAN, 8).to_le_bytes()[GENERIC] == 0 {
        return Ok(());
    }
    visit_yard(cx, seat, None, |slot| {
        sink.push(code(class::CHOOSE, encode(slot)))
    })
}

/// Answers a delve `CHOOSE` action in the mana window: validates every
/// condition `list` checks, exiles the chosen graveyard card through
/// `act::act`, and lowers `PLAN[GENERIC]` by one (CR 702.66a, 601.2h).
pub(crate) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE || delve_face(cx, f).is_none() {
        return Err(StepError::OutOfRange);
    }
    let slot = decode(action).ok_or(StepError::OutOfRange)?;
    if cx.read(f.at as usize + PLAN, 8).to_le_bytes()[GENERIC] == 0 {
        return Err(StepError::OutOfRange);
    }
    let (obj, exile) = {
        let r = cx.g.regions();
        let gy = zone::graveyard(usize::from(seat));
        let s = r
            .slots
            .get(usize::from(slot))
            .ok_or(StepError::OutOfRange)?;
        if s.zone != gy || s.status & (status::TOKEN | status::COPY) != 0 {
            return Err(StepError::OutOfRange);
        }
        (
            ObjRef {
                slot,
                incarnation: s.incarnation,
            },
            zone::exile(r.n),
        )
    };
    if pull_zone_repl(cx)? {
        cx.pull(ViewId::Chars)?;
        if exile_prohibited(cx, slot) {
            return Err(StepError::OutOfRange);
        }
    }
    let ev = [Event::zone_move(
        0,
        obj.to_u32(),
        pack_dest(exile, Pos::Top),
        Cause::Exile,
    )];
    let env = &mut *cx.env;
    let acted = crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &ev, &[], &[])
        .map_err(|e| super::super::replace::step_error(e, f))?;
    match acted {
        Acted::Done {
            emitted, result, ..
        } => {
            if result & crate::replace::result::SKIPPED == 0 && emitted == 0 {
                return Err(StepError::OutOfRange);
            }
            convoke::dec_plan_pip(cx, f, GENERIC as u8)
        }
        Acted::Suspended { .. } => convoke::set_pending_pip(cx, f, GENERIC as u8),
    }
}

/// Counts exilable cards in `seat`'s graveyard (excluding optional `skip`, a
/// spell priced for casting from the graveyard, CR 601.2a), capped at `u8::MAX`.
#[cold]
#[inline(never)]
pub(super) fn units_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    skip: Option<u16>,
) -> Result<u8, StepError> {
    let mut count = 0u8;
    visit_yard(cx, seat, skip, |_| {
        count = count.saturating_add(1);
        count < u8::MAX
    })?;
    Ok(count)
}
