//! `gx-core::control::combat::enlist`: optional attack enlist cost (CR 702.154a,
//! 508.1g) and its keyword trigger (CR 702.154a, 608.2h).
//!
//! The choice is one pick list per enlist attacker: `CHOOSE | 0` (do not
//! enlist), then `CHOOSE | OBJECT_BASE + slot` for each creature that may be
//! tapped. A pick taps that creature at once (so the 508.1i mana window cannot
//! also tap it, and the 508.1a undo mark rolls it back, CR 508.1j) and records
//! [`link::ENLISTED_BY`] on it; [`pend_all`] turns each record into one
//! trigger when the declaration closes.
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md).

use gx_state::event::emit::{act_kind, combat_role};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::status;

use super::attack::{CURSOR, SEAT, pc};
use super::checks::Active;
use super::exert::attacker;
use super::{SlotSet, Unit, kw, ty};
use crate::act::acts_on;
use crate::control::step::{Proposed, propose_one};
use crate::control::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use crate::legal::operand::OBJECT_BASE;
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::marks::{link, used_rows};

/// Whether combat row `obj` is a declared attacker.
fn attacks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
) -> bool {
    (0..super::n_rows(cx.g)).any(|i| {
        super::row(cx.g, i)
            .is_some_and(|c| c.obj == obj && super::is(cx.g, &c, combat_role::ATTACKER))
    })
}

/// CR 702.154a, 702.154c, 302.6: the creatures `att` (an attacker of `seat`)
/// may tap: untapped, not attacking (a vigilance attacker included), not
/// itself, and not summoning sick unless it has haste. Caller pulled `chars`.
fn picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    att: &Unit,
) -> SlotSet {
    let mut set: SlotSet = [0; crate::control::activate::SLOT_WORDS];
    let field = super::field(cx);
    for slot in super::members(&field, 0) {
        let Some(u) = super::unit(cx, slot) else {
            continue;
        };
        let sick = u.status & status::SICK != 0 && !u.any(kw::HASTE);
        if u.controller != seat
            || u.types & ty::CREATURE == 0
            || sick
            || u.status & (status::TAPPED | status::ATTACKING) != 0
            || u.obj.slot == att.obj.slot
            || attacks(cx, u.obj.to_u32())
        {
            continue;
        }
        if let Some(w) = set.get_mut(slot / 32) {
            *w |= 1 << (slot % 32);
        }
    }
    set
}

/// CR 702.154a: poses one pick list for each declared attacker with
/// `MayEnlist` and at least one creature to tap.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let cur = cx.read(at + CURSOR, 2) as usize;
    super::pull(cx)?;
    let active = Active::collect(cx);
    if active.has_may_enlist() {
        for i in cur..super::n_rows(cx.g) {
            let Some((_, u)) = attacker(cx, i) else {
                continue;
            };
            if active.may_enlist(&u) && picks(cx, seat, &u).iter().any(|&w| w != 0) {
                cx.set(at + CURSOR, 2, i as u64)?;
                let kind = DecisionKind::Choose;
                return Ok(Flow::Decide(Ask {
                    seat,
                    answerer: seat,
                    kind,
                }));
            }
        }
    }
    cx.set_pc(f.at, pc::TOTAL).map(|()| Flow::Continue)
}

/// Legal list at `pc::ENLIST`: `CHOOSE | 0` (do not enlist), then each
/// creature the attacker at `CURSOR` may tap, by slot.
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let i = cx.read(at + CURSOR, 2) as usize;
    super::pull(cx)?;
    if !sink.push(code(class::CHOOSE, 0)) {
        return Ok(());
    }
    let Some((_, u)) = attacker(cx, i) else {
        return Ok(());
    };
    let set = picks(cx, seat, &u);
    for slot in super::members(&set, 0) {
        if !sink.push(code(class::CHOOSE, OBJECT_BASE + slot as u32)) {
            break;
        }
    }
    Ok(())
}

/// Answers `pc::ENLIST`: advances `CURSOR`; a pick taps that creature (CR 702.154a)
/// and records [`link::ENLISTED_BY`] on it with the attacker's tag.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let i = cx.read(at + CURSOR, 2) as usize;
    super::pull(cx)?;
    let arg = arg_of(action);
    if arg == 0 {
        return cx.set(at + CURSOR, 2, (i + 1) as u64);
    }
    let slot = arg.checked_sub(OBJECT_BASE).ok_or(StepError::OutOfRange)? as usize;
    let (Some((att, au)), Some(tu)) = (attacker(cx, i), super::unit(cx, slot)) else {
        return Err(StepError::OutOfRange);
    };
    let set = picks(cx, seat, &au);
    if set
        .get(slot / 32)
        .is_none_or(|w| w & (1 << (slot % 32)) == 0)
    {
        return Err(StepError::OutOfRange);
    }
    cx.set(at + CURSOR, 2, (i + 1) as u64)?;
    let obj = tu.obj.to_u32();
    if propose_one(cx, f.at, Event::tap(0, obj))? == Proposed::Done(0) {
        return Ok(());
    }
    let w = u32::from(link::ENLISTED_BY) | (u32::from(crate::trigger::link::tag(att)) << 16);
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::LinkSet, b).with_a(obj).with_b(w), &[])?;
    // CR 702.154c: the attacker enlists the creature as that one is tapped.
    if acts_on::heard(cx.env.derive.prog) {
        let ev = acts_on::event(act_kind::ENLISTS, seat, (att, obj));
        propose_one(cx, f.at, ev)?;
    }
    Ok(())
}

/// CR 702.154a: pends one keyword trigger for each [`link::ENLISTED_BY`]
/// record (source the attacker, its one event-group member the tapped
/// creature). The records stay until the combat phase ends
/// (`control::step::ends`) so filters asking whether an attacker enlisted a
/// creature this combat (CR 702.154c) can still read them. Assumes `chars` was
/// pulled.
pub(super) fn pend_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    let mut from = 0usize;
    loop {
        let Some((row, owner, val)) = ({
            let r = cx.g.regions();
            used_rows(r.links_free, r.links.len()).find_map(|j| {
                if j < from {
                    return None;
                }
                let rec = r.links.get(j)?;
                (rec.link == link::ENLISTED_BY).then_some((j, rec.owner, rec.value))
            })
        }) else {
            return Ok(());
        };
        from = row + 1;
        let att = (0..super::n_rows(cx.g))
            .filter_map(|i| attacker(cx, i))
            .find(|&(obj, _)| crate::trigger::link::tag(obj) == val)
            .map(|(obj, _)| obj);
        if let Some(att) = att {
            super::pull(cx)?;
            let prog = cx.env.derive.prog;
            crate::trigger::keyword::pend_enlist::<J, L, G>(
                cx.g,
                cx.d,
                cx.log,
                prog,
                seat,
                (att, owner),
            )
            .map_err(crate::trigger::step_error)?;
        }
    }
}
