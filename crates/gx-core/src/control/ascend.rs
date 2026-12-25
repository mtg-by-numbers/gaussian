//! `gx-core::control::ascend`: Ascend static ability check (CR 702.131b, 702.131c, 702.131d).
//!
//! Ascend on a permanent is a static ability (not a CR 704 state-based action):
//! as soon as its controller controls ten or more permanents and does not have
//! the city's blessing, that player gets the city's blessing for the rest of
//! the game (CR 702.131b, 702.131c), and continuous effects are reapplied
//! before checking for triggered abilities (CR 702.131d).
//!
//! When `!prog.has_ascend()`, both entry points ([`hook`] from
//! `control::priority::sba_hook` and [`grant_before_triggers`] from
//! `trigger::after_write`) return immediately after one flag read.
//!
//! Design: [09-sba.md](../../../../docs/hld/09-sba.md), [06-layers.md](../../../../docs/hld/06-layers.md);
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event, EventKind as K, designation, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d04_control_stack::FramePriority;
use gx_state::zone::{self, status};
use gx_view::ce::part::{Program, static_cond};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

use super::priority::flag as prio_flag;
use super::{Ctx, Flow, FrameKind, GameStore, StepError, sba};
use crate::act;
use crate::trigger::TrigError;

const FLAGS: usize = offset_of!(FramePriority, flags);
const BLESSING_BIT: u8 = 1 << designation::CITYS_BLESSING;

/// Whether face `(card, face)` carries an Ascend static ability (CR 702.131b).
fn face_has_ascend(prog: &dyn Program, card: u16, face: u8) -> bool {
    let n = prog.statics(card, face).len().min(usize::from(u8::MAX));
    (0..n).any(|i| prog.static_cond(card, face, i as u8) == static_cond::TEN_PERMANENTS)
}

/// Bitmask of live seats that do not yet hold the city's blessing, control an
/// Ascend permanent, and control at least ten phased-in battlefield permanents
/// (CR 702.131b, 702.26b, 708.2a, 613.1b, 613.1f).
///
/// Requires `ViewId::Chars` to be current in `d`.
fn qualifying_seats<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &D,
    prog: &dyn Program,
) -> u8 {
    let f = g.facts();
    let n_seats = f.n_seats.min(f.n).min(8);
    let mut need = 0u8;
    for (i, s) in f.seats.iter().take(n_seats).enumerate() {
        let bit = 1u8 << i;
        if f.left & bit == 0 && s.designations & BLESSING_BIT == 0 {
            need |= bit;
        }
    }
    if need == 0 {
        return 0;
    }
    let v = d.view();
    let outlasts = |rec: &_| super::step::outlasts_phasing(prog, rec);
    if gx_view::ce::watch(g, &v, gx_view::ce::Point::Check, &outlasts, &mut []).total != 0 {
        return 0;
    }
    let copies = chars::copies(v.ce_orders);
    let mut count = [0u16; 8];
    let mut has_ascend = 0u8;
    for &si_u16 in zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n)) {
        let si = usize::from(si_u16);
        let Some(slot) = f.slots.get(si) else {
            continue;
        };
        if slot.status & status::PHASED_OUT != 0 {
            continue;
        }
        let ch = chars::get(&v, si);
        let ctl = usize::from(ch.map_or_else(|| slot.controller(), |e| e.controller()));
        if ctl >= 8 || need & (1u8 << ctl) == 0 {
            continue;
        }
        if let Some(c) = count.get_mut(ctl) {
            *c = c.saturating_add(1);
        }
        let bit = 1u8 << ctl;
        if has_ascend & bit == 0
            && slot.status & status::FACE_DOWN == 0
            && ch.is_none_or(|e| e.flags & ch_flag::LOST_ALL == 0)
            && let Some((card, face)) = chars::ability_face(prog, copies, slot, v.chars, si)
            && face_has_ascend(prog, card, face)
        {
            has_ascend |= bit;
        }
    }
    let mut out = 0u8;
    for (s, &n) in count.iter().enumerate() {
        let bit = 1u8 << s;
        if has_ascend & bit != 0 && ascended(n) {
            out |= bit;
        }
    }
    out
}

/// Seat-check hook run from [`super::priority::sba_hook`] after durations and
/// a departure's rest, before SBAs and triggers (CR 702.131b, 117.5). Costs
/// one flag read when the program has no Ascend permanent.
#[inline]
pub fn hook<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    if !cx.env.derive.prog.has_ascend() {
        return Ok(None);
    }
    hook_cold(cx)
}

#[cold]
#[inline(never)]
fn hook_cold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    let Some(top) = cx.top().filter(|t| t.kind == FrameKind::Priority) else {
        return Ok(None);
    };
    cx.env
        .derive
        .pull(&*cx.g, cx.d, ViewId::Chars)
        .map_err(super::derive_error)?;
    let mask = qualifying_seats(&*cx.g, cx.d, cx.env.derive.prog);
    if mask == 0 {
        return Ok(None);
    }
    let mut rows = [Event::ZERO; 8];
    let mut n = 0usize;
    for seat in 0..8u8 {
        if mask & (1u8 << seat) != 0
            && let Some(dst) = rows.get_mut(n)
        {
            *dst = Event::new(K::Designate, 0)
                .with_seat(seat)
                .with_c(u32::from(designation::CITYS_BLESSING));
            n += 1;
        }
    }
    one_seat_point(&*cx.g, mask, 0, |ev| {
        if let Some(dst) = rows.get_mut(n) {
            *dst = ev;
            n += 1;
        }
    });
    if let Some(batch) = rows.get(..n) {
        act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut cx.env.derive, batch, &[], &[])
            .map_err(|e| super::act_error(e, StepError::Derive))?;
    }
    let at = top.at as usize + FLAGS;
    let fl = cx.read(at, 1) as u8;
    cx.set(at, 1, (fl & !(sba::QUIET | prio_flag::LOOP_DONE)) as u64)?;
    Ok(Some(Flow::Continue))
}

/// Grants the city's blessing inside `act`'s post-write phase right before
/// `trigger::after_write` pulls `trig_index` and `chars`, so continuous effects
/// gated on the blessing are reapplied before triggered abilities check
/// (CR 702.131b, 702.131d).
#[cold]
#[inline(never)]
pub(crate) fn grant_before_triggers<
    J: Journal,
    L: FullLog + ?Sized,
    G: EmitStore + Source + ?Sized,
>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    batch: u16,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 702.131d): wrong, the blessing waits for the seat
    // check after the triggers have looked.
    if gx_state::mutant::on("ascend-after-triggers") {
        return Ok(());
    }
    pcx.pull(&*g, &mut *d, ViewId::Chars)
        .map_err(TrigError::Derive)?;
    let mask = qualifying_seats(&*g, &*d, pcx.prog);
    if mask == 0 {
        return Ok(());
    }
    for seat in 0..8u8 {
        if mask & (1u8 << seat) != 0 {
            let ev = Event::new(K::Designate, batch)
                .with_seat(seat)
                .with_c(u32::from(designation::CITYS_BLESSING));
            emit::<J, L, G>(g, d, log, &ev, &[])?;
        }
    }
    let mut lost = [Event::ZERO; 8];
    let mut k = 0usize;
    one_seat_point(&*g, mask, batch, |ev| {
        if let Some(dst) = lost.get_mut(k) {
            *dst = ev;
            k += 1;
        }
    });
    for ev in lost.iter().take(k) {
        emit::<J, L, G>(g, d, log, ev, &[])?;
    }
    Ok(())
}

/// Whether a seat with `n` permanents gets the city's blessing (CR 702.131b).
#[inline]
fn ascended(n: u16) -> bool {
    n >= 10 || nine_point(n)
}

/// Engine point (CR 702.131b): wrong, nine permanents give the blessing.
/// Debug builds only.
#[cold]
fn nine_point(n: u16) -> bool {
    n == 9 && gx_state::mutant::on("ascend-at-nine")
}

/// Engine point (CR 702.131c): wrong, the city's blessing has one holder,
/// as the monarch has (`exec::status` reads it too). Debug builds only.
#[cold]
pub(crate) fn one_holder_point() -> bool {
    gx_state::mutant::on("blessing-one-holder")
}

/// With [`one_holder_point`] on, an `Undesignate` row in `batch` for each
/// seat that holds the blessing as the seats in `mask` get it.
#[cold]
fn one_seat_point<G: Source + ?Sized>(g: &G, mask: u8, batch: u16, mut push: impl FnMut(Event)) {
    if !one_holder_point() {
        return;
    }
    let f = g.facts();
    for (i, s) in f.seats.iter().take(f.n_seats.min(8)).enumerate() {
        if mask & (1u8 << i) == 0 && s.designations & BLESSING_BIT != 0 {
            push(
                Event::new(K::Undesignate, batch)
                    .with_seat(i as u8)
                    .with_c(u32::from(designation::CITYS_BLESSING)),
            );
        }
    }
}
