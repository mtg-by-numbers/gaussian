//! `gx-core::act::echo`: the "echo due" mark (CR 702.30a, 603.4).
//!
//! "At the beginning of your upkeep, if this permanent came under your
//! control since the beginning of your last upkeep, sacrifice it unless you
//! pay its echo cost." The memory "came under your control since your last
//! upkeep" is two facts of the permanent's facts word (D-ARCH1):
//! [`facts::ECHO_SEAT`] holds the controller + 1 and [`facts::ECHO_ASKED`] is
//! set once the question was asked. `Designate` of the seat is written when a
//! permanent whose face carries the entry flag [`gx_prog::enter::flags::ECHO`]
//! enters and again, with the new seat, when its control changes ([`regain`],
//! which also clears the asked fact). As the controller's upkeep begins,
//! `Designate` of the asked fact follows ([`upkeep`], [`ask`]), so the question is asked
//! once per gain: whether or not the permanent's echo triggered then, and
//! whatever becomes of the trigger. Nothing clears the facts: they go with
//! their object (CR 400.7; neither is carried).
//!
//! Cost: one flag test per entering permanent and per control change; one
//! facts-word load per permanent at an upkeep, when some face has an entry; the
//! condition is one facts-word load.

use gx_prog::enter::flags;
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::facts;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::derive::Program;

use crate::control::{Ctx, GameStore, StepError};

/// Whether the face `(card, face)` carries the echo entry flag.
pub fn is_echo(prog: &dyn Program, card: u16, face: u8) -> bool {
    prog.has_entries() && prog.entry(card, face).flags & flags::ECHO != 0
}

/// `Designate` of `id` on `obj` with `value` (zero for a flag).
fn designate(kind: K, obj: u32, id: u8, value: u32, batch: u16) -> Event {
    Event::new(kind, batch)
        .with_a(obj)
        .with_seat(SEAT_NONE)
        .with_c(u32::from(id) | value << 8)
}

/// The `Designate` row of `obj`'s echo seat: controller `seat` (CR 702.30a),
/// staged with a move that makes its object.
pub fn seat_row(obj: u32, seat: u8, batch: u16) -> Event {
    designate(
        K::Designate,
        obj,
        facts::id::ECHO_SEAT,
        u32::from(seat) + 1,
        batch,
    )
}

/// The `(seat + 1, asked)` echo facts of slot `si`, if it has a seat fact.
fn mark_of<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> Option<(u8, bool)> {
    let w = *g.regions().facts.get(si)?;
    let seat = facts::get(w, facts::ECHO_SEAT);
    (seat != 0).then(|| (seat as u8, facts::get(w, facts::ECHO_ASKED) != 0))
}

/// Whether `obj`'s echo is due for `ctl` (CR 702.30a): it is a live,
/// phased-in permanent controlled by `ctl` whose mark names `ctl` and has not
/// been asked.
pub fn due<G: EmitStore + ?Sized>(g: &mut G, obj: u32, ctl: u8) -> bool {
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(obj)) else {
        return false;
    };
    let on = r.slots.get(usize::from(si)).is_some_and(|s| {
        s.zone == bf && s.status & status::PHASED_OUT == 0 && s.controller() == ctl
    });
    on && mark_of(g, usize::from(si)).is_some_and(|(v, asked)| v == ctl + 1 && !asked)
}

/// Records that the echo question was asked for `obj` (CR 702.30a):
/// `Designate` of the asked fact; the seat stays. Nothing is written for a
/// source that has left (CR 400.7) or has no mark.
pub fn ask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
    batch: u16,
) -> Result<(), StepError> {
    let Some(si) = gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(obj)) else {
        return Ok(());
    };
    if mark_of(cx.g, usize::from(si)).is_none() {
        return Ok(());
    }
    let ev = designate(K::Designate, obj, facts::id::ECHO_ASKED, 0, batch);
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Ends the gain of each of `seat`'s marked permanents as its upkeep begins
/// (CR 702.30a): [`ask`] of each, whether or not the permanent's
/// echo triggered. One that had no abilities then, or was phased out, has not
/// come under `seat`'s control since this upkeep either. The trigger rows have
/// already read the mark, on the step's own event.
pub fn upkeep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    if !cx.env.derive.prog.has_entries() {
        return Ok(());
    }
    let mut at = 0;
    loop {
        let r = cx.g.regions();
        let seg = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
        let Some(&si) = seg.get(at) else {
            return Ok(());
        };
        at += 1;
        let Some(incarnation) = r.slots.get(usize::from(si)).map(|s| s.incarnation) else {
            continue;
        };
        if mark_of(cx.g, usize::from(si)) != Some((seat + 1, false)) {
            continue;
        }
        let obj = ObjRef {
            slot: si,
            incarnation,
        };
        let b = cx.batch()?;
        ask(cx, obj.to_u32(), b)?;
    }
}

/// A permanent that came under `seat`'s control is due for its echo again
/// (CR 702.30a): `Designate` of the new seat, and the asked fact cleared when
/// it was set.
pub fn regain<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
    seat: u8,
    batch: u16,
) -> Result<(), StepError> {
    let Some(si) = gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(obj)) else {
        return Ok(());
    };
    let asked = mark_of(cx.g, usize::from(si)).is_some_and(|(_, a)| a);
    cx.emit_with(&seat_row(obj, seat, batch), &[])?;
    if asked {
        let ev = designate(K::Undesignate, obj, facts::id::ECHO_ASKED, 0, batch);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}
