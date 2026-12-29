//! `gx-core::act::while_over`: a "for as long as" duration that ends before its effect begins (CR 611.2b).
//!
//! An ability on the stack, or a trigger that waits to be put there, makes an effect for as long as its source
//! remains tapped, stays under its controller's control or stays phased in. If that ends before the
//! ability resolves, the effect does nothing, also when the source is tapped, controlled or
//! phased in again by then: its state as the ability resolves does not tell. So [`note`] writes one link row
//! (`marks::link::WHILE_OVER`) with the batch that untaps the source, moves it to another player or
//! phases it out, and [`is_over`] is its one reader.
//!
//! On an ability on the stack the value is the durations that are over (`gx_prog::op::while_kind`). A trigger that waits is
//! no object, so its row is on its source and has the trigger's batch above the kinds; [`put`] moves it to the
//! ability. The turn sweep frees what is left.
//!
//! A duration that is over begins again when the ability itself taps its source, gives it back to the ability's
//! controller or phases it in as it resolves, before the effect: [`note`] takes the kind off the row then. The
//! same done by anything else before the resolution changes nothing.
//!
//! A copy of the ability does not take the row (CR 707.10): that the duration ended is something that
//! happened while the original was on the stack, no characteristic of it and no choice made for it. The
//! copy was not there then, so its own duration has not ended; from its making on it is noted like any other.
//!
//! Only a program with such a text has rows (`gx_prog::rare::SOURCE_WHILE`): any other pays no test of its own.
//!
//! A permission to play an exiled card for as long as its player controls the source ends here too, for good
//! ([`permit::lost`]).
//!
//! What the row does not tell, [`Exec::begins`](crate::exec::Exec) asks: "for as long as you control" the source
//! begins only if the ability's controller controls it now, which a copy made after the source changed hands does not see.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md).

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode, while_kind};
use gx_prog::side::until;
use gx_state::event::emit::{LINK_BY_VALUE, pflag};
use gx_state::event::{EmitError, EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::ce::part::Program;

use crate::control::cast::origin::permit;
use crate::marks::link::WHILE_OVER;
use crate::marks::{link_value, used_rows};

/// Bits of the value that hold the kinds; the batch of a waiting trigger is above them.
const KIND_BITS: u32 = 3;

/// The durations row `ev` ends: an untap, a new controller, or phasing out, after which nothing sees the
/// permanent (CR 702.26f).
fn ended_by(ev: &Event) -> u8 {
    match ev.event_kind() {
        Some(K::Untap) => while_kind::TAPPED,
        Some(K::ControlChange) => while_kind::CONTROLLED,
        Some(K::PhaseOut) => while_kind::TAPPED | while_kind::CONTROLLED | while_kind::PHASED_IN,
        _ => 0,
    }
}

/// The durations row `ev` may begin again (CR 611.2b): what is true of the source besides is asked as the
/// effect begins.
fn begun_by(ev: &Event) -> u8 {
    match ev.event_kind() {
        Some(K::Tap) => while_kind::TAPPED,
        Some(K::ControlChange) => while_kind::CONTROLLED,
        Some(K::PhaseIn) => while_kind::TAPPED | while_kind::CONTROLLED | while_kind::PHASED_IN,
        _ => 0,
    }
}

/// Whether some row of a batch may end such a duration, or begin it again.
#[inline]
pub(crate) fn ends_one(rows: &[Event]) -> bool {
    rows.iter().any(|ev| ended_by(ev) | begun_by(ev) != 0)
}

/// The durations in the text of `routine`.
fn kinds_of(prog: &dyn Program, routine: u16) -> u8 {
    let ops = match prog.trigger_by_routine(routine) {
        Some(t) => t.effect.ops,
        None => prog
            .ability_by_routine(routine)
            .map_or(&[][..], |a| a.effect.ops),
    };
    gx_prog::op::while_source(ops) | permitted(prog, routine, ops)
}

/// [`while_kind::CONTROLLED`] when `ops` give a permission to play a card for as long as its player controls the
/// source.
fn permitted(prog: &dyn Program, routine: u16, ops: &[Op]) -> u8 {
    let held = ops
        .iter()
        .filter(|op| op.is(Opcode::Permit))
        .filter_map(|op| Instr::decode(*op).ok())
        .filter_map(|i| match i.args[2] {
            Arg::Imm(k) => prog.permit(prog.permit_made(routine, u8::try_from(k).ok()?)?),
            _ => None,
        })
        .any(|p| p.until == until::ITS_EXILER_IS_CONTROLLED);
    if held { while_kind::CONTROLLED } else { 0 }
}

/// The value of a waiting trigger of batch `batch` whose durations `kinds` are over.
const fn waiting(kinds: u8, batch: u16) -> u16 {
    kinds as u16 | batch << KIND_BITS
}

/// Marks, before `rows` are written, each ability and waiting trigger whose duration one of them ends, and
/// takes the mark off the resolving ability whose duration one begins again.
#[cold]
#[inline(never)]
pub(crate) fn note<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    prog: &dyn Program,
    rows: &[Event],
    batch: u16,
) -> Result<(), EmitError> {
    // Engine point (CR 611.2b): wrong, only the state of the source as the ability resolves counts.
    if gx_state::mutant::on("while-source-reads-only-the-end") {
        return Ok(());
    }
    for ev in rows {
        if let Some((obj, now)) = begins_again(g, ev) {
            emit::<J, L, G>(g, d, log, &row(obj, now, batch), &[])?;
        }
        let ended = ended_by(ev);
        if ended == 0 {
            continue;
        }
        if ended & while_kind::CONTROLLED != 0 {
            let to = (ev.event_kind() == Some(K::ControlChange)).then(|| ev.seat());
            // Engine point (CR 611.2b): wrong, a player who gets the source back may play the cards again.
            while let Some(i) = permit::lost(&g.regions_ref(), prog, (ev.a, to))
                .filter(|_| !gx_state::mutant::on("permit-returns-with-its-exiler"))
            {
                let clear = Event::new(K::LinkClear, batch).with_c(i as u32);
                emit::<J, L, G>(g, d, log, &clear, &[])?;
            }
        }
        let mut at = 0;
        while let Some((i, obj, kinds)) = on_stack(g, prog, ev, ended, at) {
            at = i + 1;
            let was = link_value(g, obj, WHILE_OVER);
            let now = was | u16::from(kinds);
            if now != was {
                emit::<J, L, G>(g, d, log, &row(obj, now, batch), &[])?;
            }
        }
        let mut at = 0;
        while let Some((i, value)) = pending(g, prog, ev, ended, at) {
            at = i + 1;
            // Engine point (CR 611.2b, 603.3): wrong, a trigger not on the stack yet is not noted.
            if !gx_state::mutant::on("while-source-forgets-a-waiting-trigger") {
                let set = row(ev.a, value, batch).with_cause(LINK_BY_VALUE);
                emit::<J, L, G>(g, d, log, &set, &[])?;
            }
        }
    }
    Ok(())
}

fn row(owner: u32, value: u16, batch: u16) -> Event {
    Event::new(K::LinkSet, batch)
        .with_a(owner)
        .with_b(u32::from(WHILE_OVER) | u32::from(value) << 16)
}

/// The ability that resolves now and what is left of its mark, when `ev` begins a duration of it again
/// that was over (CR 611.2b, 608.2c).
fn begins_again<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> Option<(u32, u16)> {
    let kinds = u16::from(begun_by(ev));
    // Engine point (CR 611.2b): wrong, a duration that is over never begins again.
    if kinds == 0 || gx_state::mutant::on("while-source-never-begins-again") {
        return None;
    }
    // Engine point (CR 611.2b): wrong, whatever taps the source begins it again.
    let any = gx_state::mutant::on("while-source-begins-again-for-anything");
    let slot = crate::act::lki::resolving_slot(g, any)?;
    let s = g.regions().slots.get(slot)?;
    let taken = ev.event_kind() == Some(K::ControlChange) && !keeps(ev, s.controller());
    if s.stack_source != ev.a || taken {
        return None;
    }
    let obj = ObjRef {
        slot: slot as u16,
        incarnation: s.incarnation,
    }
    .to_u32();
    let was = link_value(g, obj, WHILE_OVER);
    (was & kinds != 0).then_some((obj, was & !kinds))
}

/// The first ability on the stack from slot `at` whose duration `ev` ends, and which of `ended` it has. A
/// permanent that changes to the ability's own controller ends nothing.
fn on_stack<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
    ended: u8,
    at: usize,
) -> Option<(usize, u32, u8)> {
    let r = g.regions();
    let stack = zone::stack(r.n);
    r.slots.iter().enumerate().skip(at).find_map(|(i, s)| {
        if s.zone != stack || s.stack_source != ev.a || keeps(ev, s.controller()) {
            return None;
        }
        let kinds = kinds_of(prog, s.stack_ability) & ended;
        let slot = i as u16;
        let incarnation = s.incarnation;
        (kinds != 0).then(|| (i, ObjRef { slot, incarnation }.to_u32(), kinds))
    })
}

/// The first waiting trigger from row `at` whose duration `ev` ends, and the value of its mark.
fn pending<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
    ended: u8,
    at: usize,
) -> Option<(usize, u16)> {
    let r = g.regions();
    used_rows(r.pending_free, r.pending.len())
        .filter(|&i| i >= at)
        .find_map(|i| {
            let p = r.pending.get(i)?;
            if p.source != ev.a || p.flags & pflag::PROGRAM == 0 || keeps(ev, p.controller) {
                return None;
            }
            let kinds = kinds_of(prog, p.ability) & ended;
            (kinds != 0).then(|| (i, waiting(kinds, p.batch)))
        })
}

/// Whether `ev` gives the permanent to `seat`, who controls the ability.
fn keeps(ev: &Event, seat: u8) -> bool {
    ev.event_kind() == Some(K::ControlChange) && ev.seat() == seat
}

/// The durations that ended while the trigger of `source` and batch `made` waited (CR 603.3), read as it is
/// put on the stack. Asked only where some link row is live.
pub(crate) fn waited<G: EmitStore + ?Sized>(g: &mut G, source: u32, made: u16) -> u16 {
    let r = g.regions();
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .filter(|l| {
            l.link == WHILE_OVER
                && l.owner == source
                && l.value >> KIND_BITS == made << KIND_BITS >> KIND_BITS
        })
        .fold(0, |m, l| m | l.value & ((1 << KIND_BITS) - 1))
}

/// Marks the ability `obj`, which was the trigger of `source` and batch `made`, with `kinds`, and frees the rows it had
/// while it waited once no other trigger of that batch needs them.
#[cold]
#[inline(never)]
pub(crate) fn put<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    obj: u32,
    (source, made, kinds): (u32, u16, u16),
    batch: u16,
) -> Result<(), EmitError> {
    emit::<J, L, G>(g, d, log, &row(obj, kinds, batch), &[])?;
    loop {
        let found = {
            let r = g.regions();
            let more = used_rows(r.pending_free, r.pending.len())
                .filter_map(|i| r.pending.get(i))
                .any(|p| p.source == source && p.batch == made);
            used_rows(r.links_free, r.links.len()).find(|&i| {
                !more
                    && r.links.get(i).is_some_and(|l| {
                        l.link == WHILE_OVER
                            && l.owner == source
                            && l.value >> KIND_BITS == made << KIND_BITS >> KIND_BITS
                    })
            })
        };
        let Some(i) = found else { return Ok(()) };
        let clear = Event::new(K::LinkClear, batch).with_c(i as u32);
        emit::<J, L, G>(g, d, log, &clear, &[])?;
    }
}

/// Whether the duration `dur_kind` of the resolving ability `obj` ended before its effect would begin (CR
/// 611.2b): the effect does nothing then.
pub(crate) fn is_over<G: EmitStore + ?Sized>(g: &mut G, obj: u32, dur_kind: u8) -> bool {
    let kind = while_kind::of(dur_kind);
    obj != 0 && kind != 0 && link_value(g, obj, WHILE_OVER) & u16::from(kind) != 0
}
