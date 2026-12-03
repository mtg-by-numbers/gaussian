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

use gx_prog::casting::{Casting, MAX_PER_FACE};
use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::{Event, mana as unit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};

use super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError, activate};
use super::{PLAN, SlotWalk};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::mana;

/// Encodes `(slot, pip)` as the 24-bit operand of a `CHOOSE` convoke action
/// (ascending by slot, then pip).
pub const fn encode(slot: u16, pip: u8) -> u32 {
    (pip & 7) as u32 | ((slot as u32) << 3)
}

/// Decodes a convoke action operand (or full action code) into `(slot, pip)`.
pub const fn decode(x: u32) -> (u16, u8) {
    (((x & 0x00ff_ffff) >> 3) as u16, (x & 7) as u8)
}

/// Collects active `TAP_PAY` casting records on `(card, face)`.
fn collect_records(prog: &dyn Program, card: u16, face: u8) -> ([Casting; MAX_PER_FACE], usize) {
    let mut records = [Casting::NONE; MAX_PER_FACE];
    let mut n = 0usize;
    for &c in chars::casting_active(prog, card, face).filter(|c| c.tap_pay()) {
        if let Some(dst) = records.get_mut(n) {
            *dst = c;
            n += 1;
        }
    }
    (records, n)
}

/// `(card, face)` of a `Cast` frame's face-up spell when the program has
/// casting records; `None` otherwise.
#[inline]
fn frame_card<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
    let Some((card, face)) = frame_card(cx, f) else {
        return Ok(false);
    };
    if !chars::casting_active(cx.env.derive.prog, card, face).any(|c| c.tap_pay()) {
        return Ok(false);
    }
    any_slow(cx, f, (card, face), seat)
}

#[cold]
#[inline(never)]
fn any_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (card, face): (u16, u8),
    seat: u8,
) -> Result<bool, StepError> {
    let (records, n) = collect_records(cx.env.derive.prog, card, face);
    let plan = cx.read(f.at as usize + PLAN, 8).to_le_bytes();
    let needed = needed_mask(&plan);
    if n == 0 || needed == 0 {
        return Ok(false);
    }
    cx.pull(ViewId::Chars)?;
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
    let Some((card, face)) = frame_card(cx, f) else {
        return Ok(());
    };
    if !chars::casting_active(cx.env.derive.prog, card, face).any(|c| c.tap_pay()) {
        return Ok(());
    }
    list_slow(cx, f, (card, face), seat, sink)
}

#[cold]
#[inline(never)]
fn list_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (card, face): (u16, u8),
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let (records, n) = collect_records(cx.env.derive.prog, card, face);
    let recs = records.get(..n).unwrap_or(&[]);
    let plan = cx.read(f.at as usize + PLAN, 8).to_le_bytes();
    let needed = needed_mask(&plan);
    if recs.is_empty() || needed == 0 {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    let mut walk = SlotWalk::empty();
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
    while let Some(slot) = walk.pop() {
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

/// Answers a convoke/improvise `CHOOSE` action in the mana window: validates
/// every condition `list` checks, taps the chosen permanent through `act::act`,
/// and reduces `PLAN[pip]` by one (CR 702.51a, 702.126a).
pub(crate) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let arg = arg_of(action);
    if arg >> 19 != 0 {
        return Err(StepError::OutOfRange);
    }
    let (slot, k) = decode(arg);
    let (card, face) = frame_card(cx, f).ok_or(StepError::OutOfRange)?;
    let (records, n) = collect_records(cx.env.derive.prog, card, face);
    let recs = records.get(..n).unwrap_or(&[]);
    if recs.is_empty() {
        return Err(StepError::OutOfRange);
    }
    let mut plan = cx.read(f.at as usize + PLAN, 8).to_le_bytes();
    if plan.get(usize::from(k)).copied().unwrap_or(0) == 0 {
        return Err(StepError::OutOfRange);
    }
    cx.pull(ViewId::Chars)?;
    let obj = {
        let v = cx.d.view();
        let r = cx.g.regions();
        let bf = zone::battlefield(r.n);
        let s = r
            .slots
            .get(usize::from(slot))
            .ok_or(StepError::OutOfRange)?;
        if s.zone != bf || s.status & (status::TAPPED | status::PHASED_OUT) != 0 {
            return Err(StepError::OutOfRange);
        }
        let e = chars::get(&v, usize::from(slot)).ok_or(StepError::OutOfRange)?;
        if e.controller() != seat {
            return Err(StepError::OutOfRange);
        }
        let allow = allowed_pips(recs, chars::types(&e), chars::colours(&e));
        if allow & (1 << k) == 0 {
            return Err(StepError::OutOfRange);
        }
        ObjRef {
            slot,
            incarnation: s.incarnation,
        }
    };
    let ev = [Event::tap(0, obj.to_u32())];
    let env = &mut *cx.env;
    crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &ev, &[], &[])
        .map_err(|e| super::super::replace::step_error(e, f))?;
    if let Some(p) = plan.get_mut(usize::from(k)) {
        *p -= 1;
    }
    cx.set(f.at as usize + PLAN, 8, u64::from_le_bytes(plan))
}

/// Adds tap-pay flexible units for `(card, face)` to `supply` (for permanents
/// that can pay a colour) and returns the count of generic-only tap-pay
/// permanents (colourless creatures for convoke, artifacts for improvise: they
/// pay generic pips only, never `{C}`). Skips permanents already counted as
/// ready free mana sources so dual-use mana creatures and artifacts are not
/// double-counted (CR 702.51a, 702.126a).
#[inline]
pub(crate) fn units<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (card, face): (u16, u8),
    seat: u8,
    supply: &mut mana::Supply,
) -> Result<u8, StepError> {
    if !cx.env.has_casting
        || !chars::casting_active(cx.env.derive.prog, card, face).any(|c| c.tap_pay())
    {
        return Ok(0);
    }
    units_slow(cx, (card, face), seat, supply)
}

/// [`units`] for a `Cast` frame's spell (0 for any other frame or face without
/// a `TAP_PAY` record).
#[inline]
pub(crate) fn frame_units<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    supply: &mut mana::Supply,
) -> Result<u8, StepError> {
    let Some(cf) = frame_card(cx, f) else {
        return Ok(0);
    };
    units(cx, cf, seat, supply)
}

#[cold]
#[inline(never)]
fn units_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (card, face): (u16, u8),
    seat: u8,
    supply: &mut mana::Supply,
) -> Result<u8, StepError> {
    let (records, n) = collect_records(cx.env.derive.prog, card, face);
    let recs = records.get(..n).unwrap_or(&[]);
    if recs.is_empty() {
        return Ok(0);
    }
    cx.pull(ViewId::Chars)?;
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
            if allowed_pips(recs, chars::types(&e), chars::colours(&e)) != 0 {
                walk.insert(si);
            }
        }
    }
    let mut gen_only = 0u8;
    while let Some(slot) = walk.pop() {
        if activate::counted_in_potential(cx, seat, slot) {
            continue;
        }
        let v = cx.d.view();
        let Some(e) = chars::get(&v, usize::from(slot)) else {
            continue;
        };
        let allow = allowed_pips(recs, chars::types(&e), chars::colours(&e));
        let colour_mask = allow & 0x1f;
        let can_generic = allow & (1 << GENERIC) != 0;
        if colour_mask != 0 {
            let attr = if can_generic { unit::GENERIC } else { 0 };
            if !supply.flex.push(unit::key(0, 0, attr), colour_mask) && can_generic {
                gen_only = gen_only.saturating_add(1);
            }
        } else if can_generic {
            gen_only = gen_only.saturating_add(1);
        }
    }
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
    (card, face): (u16, u8),
    cells: &mana::Supply,
    total: &Pips,
    admit: u128,
) -> Result<bool, StepError> {
    if !chars::casting_active(cx.env.derive.prog, card, face).any(|c| c.tap_pay()) {
        return Ok(false);
    }
    let mut s = *cells;
    let gen_only = units_slow(cx, (card, face), seat, &mut s)?;
    let mut t = *total;
    if let Some(g) = t.get_mut(GENERIC) {
        *g = g.saturating_sub(gen_only);
    }
    Ok(mana::pays(&s, &t, admit))
}
