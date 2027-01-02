//! `gx-core::control::cast::delve`: delve payment in the mana window
//! (CR 702.66a, 702.66b, 601.2h).
//!
//! A face with a [`gx_prog::casting::flag::DELVE`] casting record lets its
//! caster exile cards from their graveyard instead of paying generic mana
//! (`{1}` per card exiled). It does not change the spell's mana value or pay
//! coloured or `{C}` pips.
//!
//! The window lists one action, [`OPEN`], while the locked plan has a generic
//! pip left and the caster's graveyard holds a card. Answering it poses one
//! pick list: an `OBJECT` `Choose` frame ([`kind::GRAVE_ZONE`]) above the
//! `Cast` frame whose candidates are the caster's graveyard cards (never a
//! token or a copy, CR 111.7, nor a card a `CANT` exile replacement keeps),
//! `1` to the generic part's picks, then `DONE` (`choose/object.rs`). When it
//! closes, every picked card is exiled in one batch and each pays one generic
//! ([`paid`]); the window is posed again. No choice is posed per card.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#payment-order-6012h),
//! [04-control-stack.md](../../../../../docs/hld/04-control-stack.md) ("Decisions").

use gx_prog::spell::GENERIC;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};
use gx_view::repl_index;

use super::super::choose::{self, kind};
use super::super::{Ctx, FrameRef, GameStore, StepError, question};
use super::{SlotWalk, convoke};
use crate::legal::{Sink, arg_of, class, class_of, code};

pub(in crate::control) mod after;
pub(in crate::control) mod losing;

/// The window's one delve action, `CHOOSE | OPEN`: the largest operand, so
/// it sorts after every convoke/improvise action (CR 702.66a). Read as a
/// tap-pay operand it names no slot (`0xFFFF`) and the generic pip.
pub const OPEN: u32 = 0x00ff_ffff;

/// Whether `(card, face)` has an active `DELVE` casting record.
#[inline]
pub(super) fn has_delve(prog: &dyn Program, card: u16, face: u8) -> bool {
    chars::casting_active(prog, card, face).any(|c| c.delve())
}

/// Whether the card cast from the seat's graveyard delves (CR 702.66a): it is not there to be
/// exiled for itself.
pub(super) fn delves_from_yard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    grants: u8,
) -> bool {
    let yard = gx_state::zone::graveyard(usize::from(seat));
    let granted = grants & gx_prog::costmod::grant::DELVE != 0;
    (granted || (cx.env.has_casting && has_delve(cx.env.derive.prog, card, face)))
        && (cx.g.regions().slots.get(usize::from(slot))).is_some_and(|s| s.zone == yard)
}

/// `(card, face)` of `f` if `f` is a face-up `Cast` frame whose active casting
/// records or granted cost modifiers include `DELVE`; `None` otherwise.
#[inline]
pub(crate) fn delve_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<(u16, u8)>, StepError> {
    let prog = cx.env.derive.prog;
    if !(cx.env.has_cost_mods && convoke::any_given(prog)) {
        // No spell is given delve, so its own records are asked alone.
        return Ok(own_face(cx, f));
    }
    let given = convoke::tap_pay_face(cx, f)?;
    Ok(given
        .filter(|tp| tp.delves(prog))
        .map(convoke::TapPay::face))
}

/// `(card, face)` of the cast in frame `f` where its own records say delve.
#[inline]
fn own_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(u16, u8)> {
    let own = convoke::frame_card(cx, f);
    own.filter(|&(card, face)| has_delve(cx.env.derive.prog, card, face))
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
/// graveyard in ascending slot order, excluding `skip`, any slot in `claimed`
/// (already reserved by a graveyard-exile mana ability, CR 118.10), and any
/// card blocked by a `CANT` exile replacement. Stops early when `f` returns
/// `false`.
fn visit_yard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    skip: Option<u16>,
    claimed: Option<&[u32; super::super::activate::SLOT_WORDS]>,
    mut f: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, u16) -> Result<bool, StepError>,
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
            if skip == Some(si)
                || claimed.is_some_and(|c| {
                    c.get(usize::from(si) / 32)
                        .is_some_and(|w| w & (1 << (si % 32)) != 0)
                })
            {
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
        if !f(cx, slot)? {
            break;
        }
    }
    Ok(())
}

/// Whether the window offers [`OPEN`] on frame `f`: a delve face, a generic
/// pip left in the locked plan, and a card in `seat`'s graveyard. No per-card
/// test: the pick list marks its candidates when it is posed (CR 702.66a).
#[inline]
pub(crate) fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    if delve_face(cx, f)?.is_none() {
        return Ok(false);
    }
    if cx.read_plan(f.at as usize).generic == 0 {
        return Ok(false);
    }
    let r = cx.g.regions();
    let gy = zone::graveyard(usize::from(seat));
    Ok(!zone::segment(r.order, r.zones, r.index, gy).is_empty())
}

/// Appends the window's [`OPEN`] action for `seat` on frame `f` to `sink`
/// when [`any`] holds (CR 702.66a).
#[inline]
pub(crate) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if any(cx, f, seat)? {
        sink.push(code(class::CHOOSE, OPEN));
    }
    Ok(())
}

/// Whether `action` is the window's delve action.
pub const fn is_code(action: u32) -> bool {
    class_of(action) == class::CHOOSE && arg_of(action) == OPEN
}

/// Answers [`OPEN`]: poses the pick list, a `Choose` frame above `f` whose
/// candidates are `seat`'s exilable graveyard cards, `0` to the generic part's
/// picks (CR 702.66a, 601.2h; module docs).
pub(crate) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    action: u32,
) -> Result<(), StepError> {
    if !is_code(action) || !any(cx, f, seat)? {
        return Err(StepError::OutOfRange);
    }
    let generic = cx.read_plan(f.at as usize).saturating_pips()[7];
    let lost = losing::lost(cx, f, seat)?.unwrap_or(losing::Lost::NONE);
    let spec = choose::Spec {
        kind: kind::OBJECT | kind::GRAVE_ZONE,
        seat,
        // One card at least, as a convoke list ([`convoke::answer`]).
        min: 1,
        max: lost.most.unwrap_or(generic).min(generic),
        apnap: false,
        dest: f.at,
        reg: 0,
    };
    let at = choose::push(cx, &spec)?;
    visit_yard(cx, seat, None, None, |cx, slot| {
        if question::hand::has(&lost.cards, slot) {
            return Ok(true);
        }
        choose::object::mark(cx, at, slot).map(|()| true)
    })?;
    choose::clamp_bounds(cx, at)
}

/// The pick list closed with `n` cards picked: each pays one generic of the
/// `Cast` frame at `dest` (CR 702.66a); their exile rows move in one batch
/// (CR 601.2h).
pub(crate) fn paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    n: u8,
) -> Result<(), StepError> {
    let mut plan = cx.read_plan(usize::from(dest));
    plan.generic = plan.generic.saturating_sub(u16::from(n));
    cx.write_plan(usize::from(dest), plan)
}

/// The exile row of a picked graveyard card `o` (CR 702.66a).
pub(crate) fn exile_row(o: ObjRef, n: usize) -> Event {
    Event::zone_move(
        0,
        o.to_u32(),
        pack_dest(zone::exile(n), Pos::Top),
        Cause::Exile,
    )
}

/// Counts exilable cards in `seat`'s graveyard (excluding optional `skip`, a
/// spell priced for casting from the graveyard, CR 601.2a, and any slot in
/// `claimed` already used by a graveyard-exile mana ability, CR 118.10),
/// capped at `u8::MAX`.
#[cold]
#[inline(never)]
pub(super) fn units_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    skip: Option<u16>,
    claimed: Option<&[u32; super::super::activate::SLOT_WORDS]>,
) -> Result<u8, StepError> {
    let mut count = 0u8;
    visit_yard(cx, seat, skip, claimed, |_, _| {
        count = count.saturating_add(1);
        Ok(count < u8::MAX)
    })?;
    Ok(count)
}
