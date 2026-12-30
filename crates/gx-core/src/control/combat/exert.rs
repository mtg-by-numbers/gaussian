//! `gx-core::control::combat::exert`: optional attack exert cost (CR 508.1g,
//! 701.43d) and linked "when you do" trigger (CR 607.2h).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md).

use gx_state::event::emit::{act_kind, combat_flag, combat_role};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::status;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::Unit;
use super::attack::{CURSOR, SEAT, pc};
use super::checks::Active;
use super::require::EXERT_LINK;
use crate::control::step::stage;
use crate::control::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::marks::{link, link_value, used_rows};

pub(super) fn attacker<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    i: usize,
) -> Option<(u32, Unit)> {
    let c = super::row(cx.g, i)?;
    if c.flags & combat_flag::ENTERED != 0 || !super::is(cx.g, &c, combat_role::ATTACKER) {
        return None;
    }
    let u = super::unit(cx, ObjRef::from_u32(c.obj).slot as usize)?;
    Some((c.obj, u))
}

/// Leaves the exert stage for the enlist stage, its cursor at the first row.
fn leave<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    cx.set(f.at as usize + CURSOR, 2, 0)?;
    cx.set_pc(f.at, pc::ENLIST).map(|()| Flow::Continue)
}

/// CR 508.1g: offers `YesNo` for each declared attacker with `MayExert`.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let cur = cx.read(at + CURSOR, 2) as usize;
    super::pull(cx)?;
    let active = Active::collect(cx);
    if !active.has_may_exert() {
        return leave(cx, f);
    }
    for i in cur..super::n_rows(cx.g) {
        if attacker(cx, i).is_some_and(|(_, u)| active.may_exert(&u).is_some()) {
            cx.set(at + CURSOR, 2, i as u64)?;
            let kind = DecisionKind::Choose;
            return Ok(Flow::Decide(Ask {
                seat,
                answerer: seat,
                kind,
            }));
        }
    }
    leave(cx, f)
}

/// Legal list at `pc::EXERT`: `CHOOSE | 0` (no) then `CHOOSE | 1` (yes).
pub(super) fn enumerate(sink: &mut Sink) {
    if sink.push(code(class::CHOOSE, 0)) {
        let _ = sink.push(code(class::CHOOSE, 1));
    }
}

/// Answers `pc::EXERT`: advances `CURSOR` and on yes records `link::EXERT_ATTACK`.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE || arg_of(action) > 1 {
        return Err(StepError::OutOfRange);
    }
    let at = f.at as usize;
    let i = cx.read(at + CURSOR, 2) as usize;
    cx.set(at + CURSOR, 2, (i + 1) as u64)?;
    // Engine point (CR 701.43d, 508.1g): declining still exerts the attacker.
    if arg_of(action) == 0 && !gx_state::mutant::on("exert-attack-always-fires") {
        return Ok(());
    }
    super::pull(cx)?;
    let (Some((obj, u)), active) = (attacker(cx, i), Active::collect(cx)) else {
        return Ok(());
    };
    let Some((trig, at)) = active.may_exert(&u) else {
        return Ok(());
    };
    // CR 607.2h: the component that says it is the one whose linked ability triggers.
    let nth = component_of(cx, usize::from(u.obj.slot), at);
    let val = 0x8000u16 | nth << 8 | u16::from(trig);
    let w = u32::from(link::EXERT_ATTACK) | (u32::from(val) << 16);
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::LinkSet, b).with_a(obj).with_b(w), &[])?;
    Ok(())
}

fn linked_routine<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
    val: u16,
) -> Option<u16> {
    let trig_idx = ((val & 0xFF) as u8).checked_sub(1)?;
    let o = ObjRef::from_u32(obj);
    let si = usize::from(o.slot);
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    let r = cx.g.regions();
    let patches = &*r.patches;
    let s = r.slots.get(si)?;
    if s.incarnation != o.incarnation || s.status & status::PHASED_OUT != 0 {
        return None;
    }
    let copies = chars::copies(v.ce_orders);
    let mut faces = chars::ability_faces(prog, (copies, patches), s, v.chars, si);
    let (card, face) = faces.nth(usize::from(val >> 8 & 0xF))?;
    prog.trigger(card, face, trig_idx).map(|t| t.effect.routine)
}

/// Which component of the permanent in slot `si` the face `at` is, 0 for the top (CR 702.140e).
fn component_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
    at: (u16, u8),
) -> u16 {
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    let r = cx.g.regions();
    let patches = &*r.patches;
    let copies = chars::copies(v.ce_orders);
    let nth = r.slots.get(si).and_then(|s| {
        chars::ability_faces(prog, (copies, patches), s, v.chars, si).position(|f| f == at)
    });
    nth.unwrap_or(0) as u16
}

/// Applies recorded attack exert costs, stages `Act(EXERTED)`, and pends linked
/// triggers (CR 508.1j, 701.43a, 701.43d, 607.2h). Assumes `chars` was pulled.
pub(super) fn apply_and_pend<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    k: &mut usize,
) -> Result<(), StepError> {
    // Read before the loop: a row is cleared as its attacker is applied.
    let every = gx_state::mutant::on("exert-linked-trigger-for-every-attacker");
    let any_val = every.then(|| other_exert_value(cx)).flatten();
    for i in 0..super::n_rows(cx.g) {
        let Some((obj, _)) = attacker(cx, i) else {
            continue;
        };
        let Some((row_idx, val)) = ({
            let r = cx.g.regions();
            used_rows(r.links_free, r.links.len()).find_map(|j| {
                let rec = r.links.get(j)?;
                (rec.owner == obj && rec.link == link::EXERT_ATTACK).then_some((j, rec.value))
            })
        }) else {
            // Engine point `exert-linked-trigger-for-every-attacker` (debug
            // builds only, CR 607.2h): an attacker that did not exert still
            // pends the linked trigger when another attacker exerted.
            if every
                && let Some(val) = any_val
                && let Some(ability) = linked_routine(cx, obj, val)
            {
                let b = cx.batch()?;
                crate::trigger::door::pend_row::<J, L, G>(
                    (cx.g, cx.d, cx.log),
                    (obj, seat, ability),
                    b,
                )
                .map_err(crate::trigger::step_error)?;
            }
            continue;
        };
        let routine = linked_routine(cx, obj, val);
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::LinkClear, b).with_c(row_idx as u32), &[])?;
        // Engine point (CR 701.43d): skip applying the exert untap lock.
        if !gx_state::mutant::on("exert-attack-skips-untap-lock") {
            let (prev, bit) = (link_value(cx.g, obj, EXERT_LINK), 1u16 << seat);
            if prev & bit == 0 {
                let w = u32::from(EXERT_LINK) | (u32::from(prev | bit) << 16);
                cx.emit_with(&Event::new(K::LinkSet, b).with_a(obj).with_b(w), &[])?;
            }
        }
        let act = Event::new(K::Act, 0)
            .with_a(obj)
            .with_seat(seat)
            .with_cause(act_kind::EXERTED);
        stage(cx, *k, act)?;
        *k += 1;
        // Engine point (CR 701.43d, 607.2h): drop the linked "when you do" trigger.
        if let Some(ability) = routine
            && !gx_state::mutant::on("exert-attack-no-linked-trigger")
        {
            // CR 603.2d: as often as it triggers, for the exerted attacker.
            super::pull(cx)?;
            let prog = cx.env.derive.prog;
            for _ in 0..crate::trigger::times(cx.g, &*cx.d, prog, obj, &act) {
                crate::trigger::door::pend_row::<J, L, G>(
                    (cx.g, cx.d, cx.log),
                    (obj, seat, ability),
                    b,
                )
                .map_err(crate::trigger::step_error)?;
            }
        }
    }
    Ok(())
}

/// The recorded value of any attack exert row (the debug-build engine point
/// of CR 607.2h reads it for an attacker that did not exert).
fn other_exert_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Option<u16> {
    let r = cx.g.regions();
    used_rows(r.links_free, r.links.len()).find_map(|j| {
        let rec = r.links.get(j)?;
        (rec.link == link::EXERT_ATTACK).then_some(rec.value)
    })
}
