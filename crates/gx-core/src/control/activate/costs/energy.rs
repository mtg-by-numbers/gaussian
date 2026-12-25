//! `gx-core::control::activate::costs::energy`: paying energy as a cost
//! ([`spell_legs::PAY_ENERGY`], CR 107.14, 118.3, 602.2b).
//!
//! The payer removes that many energy counters from themselves, one
//! `RemoveCounters` row through `act` (D4), so a replacement or a look-back
//! trigger sees the payment. A payer holding fewer is never offered the
//! ability (CR 118.3), and a row a replacement drops fails the leg.
//!
//! Cost: only an ability with the leg reaches this module; one read of the
//! payer's seat row.

use gx_prog::spell::Leg;
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind, counter};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{OBJ, PART, Paid, emit};

/// The energy counters `seat` holds.
pub(in crate::control::activate) fn held<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> u32 {
    cx.g.regions()
        .seats
        .get(usize::from(seat))
        .map_or(0, |s| u32::from(s.energy))
}

/// Whether `seat` holds `n` energy counters (CR 107.14, 118.3).
fn enough<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    n: u32,
) -> bool {
    // Engine point (CR 107.14, 118.3): wrong, a payment of more than the
    // payer holds is still offered.
    gx_state::mutant::on("energy-cost-offered-short") || held(cx, seat) >= n
}

/// The event by which `seat` pays `n` energy for the source `src` (CR 107.14, 122.6): a seat
/// row; the payer holds the counters, the source rides in `b`.
fn event(seat: u8, src: u32, n: u32) -> Event {
    Event::new(EventKind::RemoveCounters, 0)
        .with_seat(seat)
        .with_b(src)
        .with_c(u32::from(counter::ENERGY) | n.min(0xff_ffff) << 8)
}

/// Whether an effect says that `seat` can't lose `n` energy counters (CR 614.17b).
fn cant<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    n: u32,
) -> bool {
    super::counters::watched(cx) && super::tap::forbidden(cx, &event(seat, 0, n)).unwrap_or(false)
}

/// Whether `seat` can pay every energy leg of `costs` together, their
/// amounts summed (CR 107.14, 118.3).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    costs: &[Leg],
) -> bool {
    let n: u32 = costs
        .iter()
        .filter(|l| l.kind == spell_legs::PAY_ENERGY)
        .map(|l| u32::from(l.n))
        .sum();
    n == 0 || enough(cx, seat, n) && !cant(cx, seat, n)
}

/// How many times the cost-only frame `f` pays its energy: the number a
/// payment of "any amount" picked (CR 107.14, 107.1b, `exec::pay::SCALE_AT`),
/// else once.
fn times<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u32 {
    use crate::exec::pay::{SCALE_AT, SCALE_ON};
    if cx.read(f.at as usize + super::super::FLAGS, 1) as u8 & super::super::flag::COST_ONLY == 0 {
        return 1;
    }
    let s = cx.read(f.at as usize + SCALE_AT, 2) as u16;
    if s & SCALE_ON == 0 {
        return 1;
    }
    // Engine point (CR 107.14, 107.1b): wrong, the pick pays one counter.
    if gx_state::mutant::on("energy-any-pays-one") {
        return 1;
    }
    u32::from(s & !SCALE_ON)
}

/// The most times `costs`' energy can be paid by `seat`, a bound for a pick
/// of "any amount" (CR 107.14, 118.3); `None` when it has no energy leg.
pub(crate) fn most<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    costs: &[Leg],
) -> Option<u32> {
    let each: u32 = costs
        .iter()
        .filter(|l| l.kind == spell_legs::PAY_ENERGY)
        .map(|l| u32::from(l.n))
        .sum();
    (each > 0).then(|| {
        if cant(cx, seat, each) {
            0
        } else {
            held(cx, seat) / each
        }
    })
}

/// Removes `n` energy counters from `seat` (once for each unit of the
/// frame's pick, CR 107.1b) and moves past the leg (`nx`).
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    n: u16,
    nx: u8,
) -> Result<Paid, StepError> {
    let n = u32::from(n).saturating_mul(times(cx, f));
    if !enough(cx, seat, n) {
        return Ok(Paid::Fail);
    }
    cx.set(f.at as usize + PART, 1, u64::from(nx))?;
    // Engine point (CR 107.14): wrong, one counter leaves whatever the cost.
    let take = if gx_state::mutant::on("energy-cost-takes-one") {
        n.min(1)
    } else {
        n
    };
    let ev = event(seat, cx.read(f.at as usize + OBJ, 4) as u32, take);
    if !emit(cx, f, &ev)? {
        return Ok(Paid::Fail);
    }
    Ok(Paid::On(Flow::Continue))
}
