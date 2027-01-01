//! `gx-core::control::replace::entry::attacks`: what a creature attacks that a replacement effect makes enter
//! tapped and attacking (CR 508.4, 614.1d; `act::joins::arrive`).
//!
//! Its controller chooses as it enters, among the defenders of `control::combat::reselect`: each opponent, each
//! planeswalker one of them controls and each battle one of them protects. The answer goes into the marker behind
//! the move, which is then like that of an effect which says itself what the creature attacks. One defender alone is
//! no choice; there is one as long as the game goes on.

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::Cause;
use gx_view::derive::ViewId;

use super::{Off, frame_row, packed};
use crate::act::joins;
use crate::control::combat::reselect;
use crate::control::{Ctx, FrameRef, GameStore, StepError};
use crate::legal::operand::{OBJECT_BASE, Ref, target};

/// Runs `each` on every defender, as a target operand, until it answers false; returns how many it saw.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut each: impl FnMut(u32) -> bool,
) -> Option<usize> {
    cx.pull(ViewId::Chars).ok()?;
    let active = cx.g.regions().turn_plan.active;
    let mut n = 0;
    while let Some(d) = reselect::defenders(cx.g, &*cx.d, active, n, None).1 {
        n += 1;
        let of = if d.target < crate::exec::SEAT_LIMIT {
            d.target
        } else {
            OBJECT_BASE + u32::from(ObjRef::from_u32(d.target).slot)
        };
        if !each(of) {
            break;
        }
    }
    Some(n)
}

/// Settles row `row` of `f` with no question when it asks for a defender and there is one alone. Whether it did.
pub(super) fn alone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Result<bool, StepError> {
    if !joins::asked(&frame_row(cx, f, &Off::at(G::SLOTS), row)) {
        return Ok(false);
    }
    let mut one = 0;
    let n = list(cx, |d| {
        one = d;
        // Engine point (CR 508.4, wrong): it attacks the first defender, and nobody is asked.
        !gx_state::mutant::on("entering-attacker-takes-the-first")
    });
    if n != Some(1) {
        return Ok(false);
    }
    answer(cx, f, row, one)?;
    Ok(true)
}

/// Writes the defender `value`, a target operand, into row `row` of `f`: a marker with its answer.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    value: u32,
) -> Result<(), StepError> {
    let o = Off::at(G::SLOTS);
    let batch = frame_row(cx, f, &o, row).batch;
    let of = match target(value) {
        Ref::Seat(s) => u32::from(s),
        Ref::Object(slot) => {
            let s = cx.g.regions().slots.get(usize::from(slot)).copied();
            let incarnation = s.ok_or(StepError::BadFrame(f.at))?.incarnation;
            ObjRef { slot, incarnation }.to_u32()
        }
    };
    let row = packed::spot(cx.g, f, &o, row)?;
    let words = Event {
        batch,
        ..joins::marker(of)
    }
    .to_bytes();
    for (i, w) in words.as_chunks::<4>().0.iter().enumerate() {
        cx.set(row + 4 * i, 4, u64::from(u32::from_le_bytes(*w)))?;
    }
    Ok(())
}

/// Of which entering object the frame `f`, a `Replace` frame in its entry stage, asks where it goes now: what a creature
/// attacks (CR 508.4) or an Aura enchants (CR 303.4f). With it the card of a token, which is no object yet (CR 111.2).
/// No object: which card goes into a library next (CR 401.4). Two that enter at one time are two questions, and this tells them apart. Read-only: only a session calls it.
pub(in crate::control) fn subject<G: EmitStore>(
    g: &mut G,
    f: FrameRef,
) -> Option<(Option<ObjRef>, Option<u16>)> {
    let o = Off::at(G::SLOTS);
    let at = usize::from(f.at) + o.count();
    let b: [u8; 2] = g.regions().frames.get(at..at + 2)?.try_into().ok()?;
    let k = usize::from(u16::from_le_bytes(b));
    let row = (0..k).find(|&i| super::asks(&packed::any_row(g, f, &o, i), false).is_some())?;
    let me = packed::any_row(g, f, &o, row);
    if !crate::act::entering::aura::object_pending(&me) {
        return None;
    }
    if crate::act::placed::is(&me) {
        return Some((None, None));
    }
    let made = |r: &Event| {
        (r.kind, r.cause) == (K::ZoneMove as u8, Cause::Create as u8) && r.a as u16 == me.a as u16
    };
    let token = (0..k)
        .map(|i| packed::any_row(g, f, &o, i))
        .find(made)
        .map(|r| r.b as u16);
    Some((Some(ObjRef::from_u32(me.a)), token))
}
