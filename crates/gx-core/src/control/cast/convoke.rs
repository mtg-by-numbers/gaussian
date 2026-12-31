//! `gx-core::control::cast::convoke`: convoke and improvise payment options
//! in the mana window (CR 702.51a, 702.51b, 702.126a).
//!
//! A face with a [`gx_prog::casting::flag::TAP_PAY`] casting record lets its
//! caster tap untapped, phased-in permanents they control whose card types
//! meet `per_types` instead of paying one pip allowed by `pips` (W, U, B, R,
//! G, C, `{S}`, generic order). Summoning sickness does not stop tapping
//! (this is not a `{T}` activated ability cost, CR 702.51a, 702.126a).
//!
//! - [`any`] tests whether the window has at least one tap-pay action.
//! - [`list`] emits `code(class::CHOOSE, encode(slot, pip))` in ascending slot
//!   then pip order.
//! - [`answer`] re-checks every rule, taps the permanent through `act::act`
//!   (so tap replacements and "becomes tapped" triggers see it), and lowers
//!   the frame's locked `PLAN` byte by one inside the cast's undo mark.
//! - [`units`] and [`pays`] account for tap-pay permanents in cast listing
//!   affordability and in `pay::stuck`, skipping permanents already counted as
//!   ready free mana sources so dual-use mana creatures and artifacts are not
//!   double-counted.
//!
//! Cost: one `has_casting()` flag test when the program has no casting record
//! (or when mana alone already pays in `pays`); one slice check when the face
//! has no `TAP_PAY` record; otherwise one `Chars` pull and one battlefield
//! walk.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#payment-order-6012h).

use core::mem::offset_of;

use gx_prog::casting::{Casting, MAX_PER_FACE};
use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::{Event, EventKind, mana as unit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{ObjRef, d06_layers::ChEntry};
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index;

use super::super::choose::{self, kind};
use super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError, activate};
use super::{PLAN, SlotWalk, total};
use crate::act::Acted;
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::mana;

mod assign;
mod beside;
mod forage;
mod grant;
mod kept;
pub(in crate::control) mod losing;
pub(crate) mod spent;
mod split;
pub(crate) use assign::{Ops, convoked_by, convoked_count};
pub(crate) use grant::TapPay;
pub(in crate::control) use grant::helped;
pub use grant::spell_records;
pub(crate) use grant::{PatchPool, has_granted_convoke};
pub(super) use grant::{
    any_given, due, grant_any_controller, grant_any_spell, grant_ignored, helps,
};

/// The window's one convoke/improvise action, `CHOOSE | OPEN` (before `delve::OPEN`).
pub const OPEN: u32 = 0x00ff_fffe;
/// Whether `action` is the window's convoke/improvise action.
pub const fn is_code(action: u32) -> bool {
    class_of(action) == class::CHOOSE && arg_of(action) == OPEN
}
/// Whether `arg` is a mana-window open action (`convoke::OPEN` or `delve::OPEN`).
pub const fn is_open_arg(arg: u32) -> bool {
    arg == OPEN || arg == super::delve::OPEN
}

use super::reserve::{set_tap_pending, tap_pending};
const PENDING_PIPS: usize = PLAN + 24;

/// Encodes `(slot, pip)` as the 24-bit operand of a `CHOOSE` convoke action
/// (ascending by slot, then pip).
pub const fn encode(slot: u16, pip: u8) -> u32 {
    (pip & 7) as u32 | ((slot as u32) << 3)
}

/// Decodes a convoke action operand (or full action code) into `(slot, pip)`.
pub const fn decode(x: u32) -> (u16, u8) {
    (((x & 0x00ff_ffff) >> 3) as u16, (x & 7) as u8)
}

/// `(card, face)` of a `Cast` frame's face-up spell when the program has
/// casting records; `None` otherwise.
#[inline]
pub(super) fn frame_card<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(u16, u8)> {
    if !cx.env.has_casting || f.kind != FrameKind::Cast {
        return None;
    }
    let o = super::obj(cx, f);
    cx.g.regions()
        .slots
        .get(usize::from(o.slot))
        .filter(|s| s.status & status::FACE_DOWN == 0)
        .map(|s| (s.card, s.face))
}

/// [`TapPay`] of `f` if `f` is a `Cast` frame whose active casting records or
/// granted tap-pay statics include a `TAP_PAY` or `DELVE` record; `None` otherwise.
#[inline]
pub(crate) fn tap_pay_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<TapPay>, StepError> {
    let Some(tp) = grant::frame_info(cx, f, true)? else {
        return Ok(None);
    };
    Ok(tp.has(cx.env.derive.prog, true).then_some(tp))
}

/// Whether `f` is a `Cast` frame with an active convoke or improvise record
/// (a `TAP_PAY` record; a `DELVE` one does not count).
pub(crate) fn tap_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    let tp = grant::frame_info(cx, f, true)?;
    Ok(tp.is_some_and(|tp| tp.has(cx.env.derive.prog, false)))
}

/// Pulls `repl_index` and reports whether any active replacement listens for
/// `EventKind::Tap`.
pub(super) fn pull_tap_repl<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    let env = &mut *cx.env;
    let idx = repl_index::pull(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work)
        .map_err(super::super::derive_error)?;
    Ok(idx.kinds() & EventKind::Tap.mask() != 0)
}

/// Whether a `class::CANT` replacement blocks tapping `slot` (CR 101.2,
/// 614.17c, 702.51a, 702.126a). Expects `Chars` and `ReplIndex` to be current.
pub(super) fn tap_prohibited<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let Some(inc) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| s.incarnation)
    else {
        return false;
    };
    let Ok(idx) = repl_index::read(&*cx.d) else {
        return false;
    };
    if idx.kinds() & EventKind::Tap.mask() == 0 {
        return false;
    }
    let obj = ObjRef {
        slot,
        incarnation: inc,
    };
    let ch = cx.d.view();
    let ev = Event::tap(0, obj.to_u32());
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

/// Lowers each `PLAN[k]` by `delta[k]` on `f` (saturating at zero).
fn sub_plan_pips<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    delta: &Pips,
) -> Result<(), StepError> {
    let mut plan = cx.read_plan(f.at as usize);
    for (p, &d) in plan.typed.iter_mut().zip(delta.iter()) {
        *p = p.saturating_sub(d);
    }
    plan.generic = plan.generic.saturating_sub(u16::from(delta[GENERIC]));
    cx.write_plan(f.at as usize, plan)
}

/// Calls `f` with each permanent of `seat` a tap of which could help to pay for `tp`, the pips `0..8` it
/// may pay (CR 702.51a, 702.126a), and whether it counts towards [`TapPay::most`]; for the judge's
/// question (`cast::question`).
pub(super) fn each_help<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    tp: TapPay,
    seat: u8,
    mut f: impl FnMut(u16, u8, bool),
) -> Result<(), StepError> {
    let check_tap = pull_tap_repl(cx)?;
    let mut open = SlotWalk::empty();
    each_untapped(cx, tp, seat, |slot, _| open.insert(slot))?;
    let (records, n) = grant::collect(cx.env.derive.prog, tp);
    let recs = records.get(..n).unwrap_or(&[]);
    while let Some(slot) = open.pop() {
        if !(check_tap && tap_prohibited(cx, slot)) {
            let e = chars::get(&cx.d.view(), slot.into());
            let (pips, types) = e.map_or((0, 0), |e| (allowed(recs, &e), chars::types(&e)));
            f(slot, pips, grant::limited(recs, types));
        }
    }
    Ok(())
}

/// [`each_help`] in no fixed order, and also those that an effect forbids to tap.
fn each_untapped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    tp: TapPay,
    seat: u8,
    mut f: impl FnMut(u16, u8),
) -> Result<(), StepError> {
    let (records, n) = grant::collect(cx.env.derive.prog, tp);
    let recs = records.get(..n).unwrap_or(&[]);
    if recs.is_empty() {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let (r, v) = (cx.g.regions(), cx.d.view());
    for &slot in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
        let s = r.slots.get(usize::from(slot));
        let up = s.is_some_and(|s| s.status & (status::TAPPED | status::PHASED_OUT) == 0);
        let up = up && !tp.keeps(slot.into());
        let e = up.then(|| chars::get(&v, slot.into())).flatten();
        let pips = e.filter(|e| e.controller() == seat);
        let pips = pips.map_or(0, |e| allowed(recs, &e));
        if pips != 0 {
            f(slot, pips);
        }
    }
    Ok(())
}

/// [`allowed_pips`] of a permanent.
fn allowed(recs: &[Casting], e: &ChEntry) -> u8 {
    allowed_pips(recs, chars::types(e), chars::colours(e))
}

/// Bitmask of pips `0..8` that a permanent of `types` and `colours` may pay
/// under `records` (CR 702.51a, 702.126a).
fn allowed_pips(records: &[Casting], types: u16, colours: u8) -> u8 {
    let mut allow = 0u8;
    for rec in records {
        if types & rec.per_types == 0 {
            continue;
        }
        for (k, &p) in rec.pips.iter().enumerate() {
            if p != 0 && (k >= 5 || colours & (1 << k) != 0) {
                allow |= 1 << k;
            }
        }
    }
    allow
}

/// Bitmask of pips `0..8` that are nonzero in `plan`.
fn needed_mask(plan: &Pips) -> u8 {
    let mut m = 0u8;
    for (k, &p) in plan.iter().enumerate() {
        if p > 0 {
            m |= 1 << k;
        }
    }
    m
}

/// Whether the payment window has at least one legal convoke/improvise action
/// for `seat` on frame `f` (CR 702.51a, 702.126a).
#[inline]
pub(crate) fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    let Some(tp) = grant::frame_info(cx, f, true)? else {
        return Ok(false);
    };
    if !tp.has(cx.env.derive.prog, false) {
        return Ok(false);
    }
    any_slow(cx, f, tp, seat)
}

#[cold]
#[inline(never)]
fn any_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    tp: TapPay,
    seat: u8,
) -> Result<bool, StepError> {
    let (records, n) = grant::collect(cx.env.derive.prog, tp);
    let plan = cx.read_plan(f.at as usize).saturating_pips();
    let needed = needed_mask(&plan);
    if n == 0 || needed == 0 {
        return Ok(false);
    }
    cx.pull(ViewId::Chars)?;
    let check_tap = pull_tap_repl(cx)?;
    let mut walk = SlotWalk::empty();
    {
        let v = cx.d.view();
        let r = cx.g.regions();
        let bf = zone::battlefield(r.n);
        for &si in zone::segment(r.order, r.zones, r.index, bf) {
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            if s.status & (status::TAPPED | status::PHASED_OUT) != 0 {
                continue;
            }
            let Some(e) = chars::get(&v, usize::from(si)) else {
                continue;
            };
            if e.controller() != seat {
                continue;
            }
            let allow = allowed_pips(
                records.get(..n).unwrap_or(&[]),
                chars::types(&e),
                chars::colours(&e),
            );
            if allow & needed != 0 {
                if !check_tap {
                    return Ok(true);
                }
                walk.insert(si);
            }
        }
    }
    while let Some(slot) = walk.pop() {
        if !tap_prohibited(cx, slot) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Appends `seat`'s legal convoke/improvise actions for frame `f` to `sink`,
/// ascending by slot then pip (CR 702.51a, 702.126a).
#[inline]
pub(crate) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let Some(tp) = grant::frame_info(cx, f, true)? else {
        return Ok(());
    };
    if !tp.has(cx.env.derive.prog, false) {
        return Ok(());
    }
    list_slow(cx, f, tp, seat, sink)
}

#[cold]
#[inline(never)]
fn list_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    tp: TapPay,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if !gx_state::mutant::on("convoke-per-object") {
        if any_slow(cx, f, tp, seat)? {
            sink.push(code(class::CHOOSE, OPEN));
        }
        return Ok(());
    }
    let (records, n) = grant::collect(cx.env.derive.prog, tp);
    let recs = records.get(..n).unwrap_or(&[]);
    let plan = cx.read_plan(f.at as usize).saturating_pips();
    let needed = needed_mask(&plan);
    if recs.is_empty() || needed == 0 {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let check_tap = pull_tap_repl(cx)?;
    let mut walk = SlotWalk::empty();
    {
        let v = cx.d.view();
        let r = cx.g.regions();
        let bf = zone::battlefield(r.n);
        for &si in zone::segment(r.order, r.zones, r.index, bf) {
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            if s.status & (status::TAPPED | status::PHASED_OUT) != 0 {
                continue;
            }
            let Some(e) = chars::get(&v, usize::from(si)) else {
                continue;
            };
            if e.controller() != seat {
                continue;
            }
            if allowed_pips(recs, chars::types(&e), chars::colours(&e)) & needed != 0 {
                walk.insert(si);
            }
        }
    }
    while let Some(slot) = walk.pop() {
        if check_tap && tap_prohibited(cx, slot) {
            continue;
        }
        let v = cx.d.view();
        let Some(e) = chars::get(&v, usize::from(slot)) else {
            continue;
        };
        let mut mask = allowed_pips(recs, chars::types(&e), chars::colours(&e)) & needed;
        while mask != 0 {
            let k = mask.trailing_zeros() as u8;
            mask &= mask - 1;
            if !sink.push(code(class::CHOOSE, encode(slot, k))) {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Answers [`OPEN`] in the mana window: poses one `OBJECT` `Choose` frame of
/// `seat`'s eligible untapped permanents, capped at payable pips (CR 702.51a, 702.126a).
pub(crate) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    action: u32,
) -> Result<(), StepError> {
    if !is_code(action) || !any(cx, f, seat)? {
        return Err(StepError::OutOfRange);
    }
    let tp = grant::frame_info(cx, f, true)?.ok_or(StepError::OutOfRange)?;
    let (records, n) = grant::collect(cx.env.derive.prog, tp);
    let recs = records.get(..n).unwrap_or(&[]);
    let plan = cx.read_plan(f.at as usize).saturating_pips();
    let (needed, rm) = (needed_mask(&plan), allowed_pips(recs, u16::MAX, 0x1f));
    let max = (0..8).filter(|&k| rm & (1 << k) != 0).fold(0u8, |a, k| {
        a.saturating_add(plan.get(k).copied().unwrap_or(0))
    });
    // CR 701.67b: where all of them are of that kind.
    let max = if grant::limited(recs, u16::MAX) {
        max.min(grant::room(recs))
    } else {
        max
    };
    let check_tap = pull_tap_repl(cx)?;
    let mut walk = SlotWalk::empty();
    let (v, r) = (cx.d.view(), cx.g.regions());
    for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
        if r.slots
            .get(usize::from(si))
            .is_some_and(|s| s.status & (status::TAPPED | status::PHASED_OUT) == 0)
            && chars::get(&v, usize::from(si)).is_some_and(|e| {
                e.controller() == seat
                    && allowed_pips(recs, chars::types(&e), chars::colours(&e)) & needed != 0
            })
        {
            walk.insert(si);
        }
    }
    let at = choose::push(
        cx,
        &choose::Spec {
            kind: kind::OBJECT,
            seat,
            // One pick at least: a list closed with none changes nothing and
            // poses the same window, which a seat could repeat without end
            // inside the cast's one open mark (CR 601.2g).
            min: 1,
            max,
            apnap: false,
            dest: f.at,
            reg: 0,
        },
    )?;
    while let Some(slot) = walk.pop() {
        if !check_tap || !tap_prohibited(cx, slot) {
            choose::object::mark(cx, at, slot)?;
        }
    }
    Ok(())
}

/// Finishes a suspended convoke tap after its `Replace` frame pops
/// (CR 118.3, 614.1, 702.51a): clears the pending pip byte and lowers
/// `PLAN[pip]` when the tap happened or a replacement dropped it: a replaced
/// cost action still pays the cost (CR 118.11), exactly as [`answer`] decides
/// for a tap dropped without a choice.
pub(crate) fn resumed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    acted: Acted,
) -> Result<(), StepError> {
    if !tap_pending(cx, f) {
        return Ok(());
    }
    let delta = cx.read(f.at as usize + PENDING_PIPS, 8).to_le_bytes();
    set_tap_pending(cx, f, false)?;
    cx.set(f.at as usize + PENDING_PIPS, 8, 0)?;
    if let Acted::Done {
        emitted, result, ..
    } = acted
        && (emitted > 0 || result & crate::replace::result::SKIPPED != 0)
    {
        return sub_plan_pips(cx, f, &delta);
    }
    Ok(())
}

/// Adds tap-pay flexible units for `(card, face)` to `supply` (for permanents
/// that can pay a colour) and returns the count of generic-only tap-pay
/// permanents (colourless creatures for convoke, artifacts for improvise: they
/// pay generic pips only, never `{C}`). Evaluates each permanent's admitted
/// mana contribution under `admit` so unadmitted mana sources still tap-pay
/// and narrower single-unit mana sources merge into one flexible unit without
/// double-counting (CR 702.51a, 702.126a). `skip` is left out of the count; `gone` is that
/// source when giving it up takes no other permanent, so that one whose mana needs it can
/// only tap to pay ([`kept::slot_mana`]).
#[inline]
pub(crate) fn units_without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    tp: TapPay,
    who: (u8, u128),
    (skip, gone): (Option<u16>, Option<u16>),
    supply: &mut mana::Supply,
) -> Result<u8, StepError> {
    if !tp.has(cx.env.derive.prog, true) {
        return Ok(0);
    }
    let who = (who, kept::Want::Printed);
    units_slow(cx, tp, who, (skip, gone, &activate::Bar::NONE), supply)
}

/// [`units`] for a `Cast` frame's spell (0 for any other frame or face without
/// a `TAP_PAY` or `DELVE` record).
#[inline]
pub(crate) fn frame_units<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    admit: u128,
    supply: &mut mana::Supply,
) -> Result<u8, StepError> {
    frame_units_without(cx, f, (seat, admit), (None, None), supply)
}

/// [`frame_units`] with `skip` and `gone` left out as [`units_without`] leaves them.
pub(crate) fn frame_units_without<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (u8, u128),
    (skip, gone): (Option<u16>, Option<u16>),
    supply: &mut mana::Supply,
) -> Result<u8, StepError> {
    let Some(tp) = grant::frame_info(cx, f, true)? else {
        return Ok(0);
    };
    if !tp.has(cx.env.derive.prog, true) {
        return Ok(0);
    }
    // The window's own bar: what the payment already tapped (`spent`); the
    // frame's total chooses the supply (`kept::Want`).
    let (bar, who) = (spent::owing(cx, f, who.0)?, (who, kept::Want::Frame(f)));
    units_slow(cx, tp, who, (skip, gone, &bar), supply)
}

/// Merges one permanent's tap-pay capability (`allow`) with its existing
/// admitted mana contribution (`sm`) in `supply`, bumping `gen_only` when the
/// permanent contributes a generic-only unit. Returns `true` when the
/// permanent's mana stays counted without its tap-pay unit (a counted
/// approximation: `env.mana_approx`).
fn merge_slot_tap_pay(
    sm: activate::SlotMana,
    allow: u8,
    supply: &mut mana::Supply,
    gen_only: &mut u8,
) -> bool {
    let tap_mask = allow & 0x3f;
    let can_generic = allow & (1 << GENERIC) != 0;
    let gen_attr = if can_generic { unit::GENERIC } else { 0 };
    match sm {
        activate::SlotMana::None => {
            if tap_mask != 0 {
                if !supply.flex.push_tap(unit::key(0, 0, gen_attr), tap_mask) && can_generic {
                    *gen_only = gen_only.saturating_add(1);
                }
            } else if can_generic {
                *gen_only = gen_only.saturating_add(1);
            }
        }
        activate::SlotMana::SingleFixed { key } => {
            let mana_mask = 1u8.checked_shl(u32::from(unit::ty(key))).unwrap_or(0);
            let mana_attr = unit::attr(key);
            if tap_mask & !mana_mask != 0 || (can_generic && mana_attr & unit::GENERIC == 0) {
                let mut next = supply.cells;
                let merged_key = unit::key(0, 0, mana_attr | gen_attr);
                if activate::unmerge_unit(&mut next, key)
                    && supply.flex.push_counted(merged_key, mana_mask | tap_mask)
                {
                    supply.cells = next;
                }
            }
        }
        activate::SlotMana::SingleFlex {
            key,
            mask: mana_mask,
        } => {
            let mana_attr = unit::attr(key);
            if tap_mask & !mana_mask != 0 || (can_generic && mana_attr & unit::GENERIC == 0) {
                let merged_key = unit::key(0, 0, mana_attr | gen_attr);
                if supply.flex.remove_one(key, mana_mask)
                    && !supply.flex.push_counted(merged_key, mana_mask | tap_mask)
                {
                    let _ = supply.flex.push_counted(key, mana_mask);
                }
            }
        }
        activate::SlotMana::Multi(shape) => {
            // CR 702.51a, 702.126a, 601.2h: one tap is the mana or the
            // tap-pay unit. The source becomes one `Multi` bucket of
            // exclusive alternatives: each mana alternative, and the unit.
            let (tap_key, tap_alt) = if tap_mask != 0 {
                (mana::coupled::tap_pay_key(gen_attr), tap_mask)
            } else if can_generic {
                (mana::coupled::tap_pay_key(0), mana::multi::GEN_ONLY)
            } else {
                return false;
            };
            let Some((mut keys, mut amts, n)) = shape.alts() else {
                return true;
            };
            let mut masks = [0u8; mana::ALTS];
            if n >= mana::ALTS {
                return true;
            }
            if let (Some(k), Some(a), Some(m)) =
                (keys.get_mut(n), amts.get_mut(n), masks.get_mut(n))
            {
                (*k, *a, *m) = (tap_key, 1, tap_alt);
            }
            let mut next = *supply;
            let ok = match (keys.get(..=n), amts.get(..=n), masks.get(..=n)) {
                (Some(k), Some(a), Some(m)) => {
                    shape.take_out(&mut next) && next.multi.push_with(k, a, m)
                }
                _ => false,
            };
            if ok {
                *supply = next;
            }
            return !ok;
        }
    }
    false
}

#[cold]
#[inline(never)]
fn units_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    tp: TapPay,
    ((seat, admit), want): ((u8, u128), kept::Want),
    (skip, gone, bar): (Option<u16>, Option<u16>, &activate::Bar),
    supply: &mut mana::Supply,
) -> Result<u8, StepError> {
    let (records, n) = grant::collect(cx.env.derive.prog, tp);
    let recs = records.get(..n).unwrap_or(&[]);
    activate::drop_takers(cx, seat, supply)?;
    let claimed = activate::claimed_pools(cx, seat, skip)?;
    let mut gen_only = if tp.delves(cx.env.derive.prog) {
        super::delve::units_slow(cx, seat, skip, claimed.as_ref().map(|(_, y)| y))?
    } else {
        0
    };
    cx.env.helpers = u32::from(gen_only);
    if recs.is_empty() {
        return Ok(gen_only);
    }
    let delve = gen_only;
    // Those that help by a waterbend cost alone, with no mana of their own.
    let mut idle = 0u8;
    let check_tap = pull_tap_repl(cx)?;
    let (mut walk, mut n) = (SlotWalk::empty(), 0u32);
    each_untapped(cx, tp, seat, |si, _| {
        let of = |(t, _): &([u32; activate::SLOT_WORDS], _)| {
            let w = t.get(usize::from(si) / 32);
            w.is_some_and(|w| w >> (si % 32) & 1 != 0)
        };
        if skip != Some(si) && !claimed.as_ref().is_some_and(of) {
            walk.insert(si);
            n += 1;
        }
    })?;
    cx.env.helpers = cx.env.helpers.saturating_add(n);
    while let Some(slot) = walk.pop() {
        if check_tap && tap_prohibited(cx, slot) {
            continue;
        }
        let sm = kept::slot_mana(cx, (seat, slot, gone), admit)?;
        let v = cx.d.view();
        let Some(e) = chars::get(&v, usize::from(slot)) else {
            continue;
        };
        let allow = allowed_pips(recs, chars::types(&e), chars::colours(&e));
        let limited = grant::limited(recs, chars::types(&e));
        if beside::merge(cx, seat, slot, (&sm, allow), supply)? {
            continue;
        }
        if limited && sm == activate::SlotMana::None {
            idle = idle.saturating_add(1);
            continue;
        }
        if merge_slot_tap_pay(sm, allow, supply, &mut gen_only) {
            cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
        }
    }
    gen_only = gen_only.saturating_add(idle.min(grant::room(recs)));
    // A leg took a candidate a payment may tap instead (CR 601.2g, `kept`).
    let at = ((recs, tp.face()), (seat, admit), (skip, gone, bar));
    let taken = claimed.as_ref().map(|c| &c.0);
    kept::choose(cx, (at, want), (taken, delve), (supply, &mut gen_only))?;
    Ok(gen_only)
}

/// Whether `cells` (plus tap-pay units for `(card, face)` if mana alone does
/// not suffice) pays `total` under `admit`. Zero extra work when mana alone
/// pays, and one flag test when the program has no casting records.
#[inline]
pub(super) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card_face: (u16, u8),
    cells: &mana::Supply,
    total: &Pips,
    admit: u128,
) -> Result<bool, StepError> {
    if mana::pays(cells, total, admit) {
        return Ok(true);
    }
    if !cx.env.has_casting {
        return Ok(false);
    }
    pays_slow(cx, seat, card_face, cells, total, admit)
}

#[cold]
#[inline(never)]
pub(super) fn pays_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card_face: (u16, u8),
    cells: &mana::Supply,
    total: &Pips,
    admit: u128,
) -> Result<bool, StepError> {
    pays_slow_skip(cx, (seat, None), card_face, cells, total, admit)
}

/// [`pays_slow`] for a spell in slot `skip`, which delve does not count among
/// the graveyard cards it may exile (CR 601.2a). Separate so the hot listing
/// path keeps [`pays_slow`]'s call shape.
#[cold]
#[inline(never)]
pub(super) fn pays_slow_skip<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: (u8, Option<u16>),
    (card, face): (u16, u8),
    cells: &mana::Supply,
    total: &Pips,
    admit: u128,
) -> Result<bool, StepError> {
    let tp = TapPay::of(cx.env.derive.prog, (card, face), cx.env.has_casting, 0);
    pays_slow_granted(cx, who, tp, cells, total, admit)
}

#[cold]
#[inline(never)]
pub(in crate::control) fn pays_slow_granted<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, skip): (u8, Option<u16>),
    tp: TapPay,
    cells: &mana::Supply,
    total: &Pips,
    admit: u128,
) -> Result<bool, StepError> {
    cx.env.helpers = u32::MAX;
    if !tp.has(cx.env.derive.prog, true) {
        return Ok(false);
    }
    let mut s = *cells;
    let who = (
        (seat, admit),
        kept::Want::Total(crate::cost::PipCost::wide(total)),
    );
    cx.env.forage_took = false;
    let gen_only = units_slow(cx, tp, who, (skip, None, &activate::Bar::NONE), &mut s)?;
    let t = mana::any::helped(total, gen_only, admit);
    let took = core::mem::take(&mut cx.env.forage_took);
    Ok(mana::pays(&s, &t, admit)
        || (took && forage::pays_without(cx, (seat, skip), tp, total, admit)?))
}
