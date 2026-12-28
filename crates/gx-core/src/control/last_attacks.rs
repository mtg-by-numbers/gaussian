//! `gx-core::control::last_attacks`: which creatures attacked in the turn that is over (CR 508.1,
//! 500.1), for a text that asks of a player's last turn.
//!
//! Just before the next turn begins, and before `TurnBegin` clears what was done in this one, the bit
//! of the player whose turn it was is set in the mark ([`link::LAST_ATTACKS`]) of each permanent that
//! was declared as an attacker, and cleared in the mark of each that was not. The other players' bits
//! stay: their last turns are the same as before. So a turn that is skipped changes nothing (CR
//! 500.11), an extra turn is a last turn as any other (500.7), and during a player's turn their last
//! turn is the one before it. A creature put onto the battlefield attacking was not declared
//! (508.4). The layers are walked again as `TurnBegin` writes the seat whose turn begins, so the mark
//! wakes nothing of its own (611.3a). A permanent that is phased out has its history too (702.26d).
//!
//! Cost: one flag test a turn for a program that does not ask; else one pass over the slots, and a
//! link row for each creature that attacked in some player's last turn.
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md).

use super::{Ctx, GameStore, StepError};
use crate::marks::{link, used_rows};
use gx_prog::side;
use gx_state::event::{Event, EventKind as K};
use gx_state::facts;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

/// Marks the attackers of the turn that is over, where the program asks.
#[inline]
pub(super) fn keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    if cx.env.derive.prog.side_flags() & side::flag(side::LAST_ATTACKS) == 0 {
        return Ok(());
    }
    mark(cx)
}

#[cold]
#[inline(never)]
fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let r = cx.g.regions();
    let (plan, slots) = (&r.turn_plan, r.slots.len());
    if plan.turn_no == 0 {
        return Ok(());
    }
    let seat = 1u16.checked_shl(plan.active.into()).unwrap_or(0);
    for si in 0..slots {
        let Some(ev) = change(cx.g, si, seat) else {
            continue;
        };
        let b = cx.batch()?;
        cx.emit_with(&Event { batch: b, ..ev }, &[])?;
    }
    Ok(())
}

/// The event that brings the mark of the permanent in slot `si` up to date for the turn of `seat`
/// (one bit), `None` when it says so already.
fn change<G: GameStore>(g: &mut G, si: usize, seat: u16) -> Option<Event> {
    let r = g.regions();
    let s = r.slots.get(si)?;
    if s.zone != gx_state::zone::battlefield(r.n) {
        return None;
    }
    let slot = u16::try_from(si).ok()?;
    let incarnation = s.incarnation;
    let obj = ObjRef { slot, incarnation }.to_u32();
    let attacked = facts::get(*r.facts.get(si)?, facts::ATTACKED_THIS_TURN) != 0;
    let row = used_rows(r.links_free, r.links.len()).find(|&i| {
        (r.links.get(i)).is_some_and(|l| l.link == link::LAST_ATTACKS && l.owner == obj)
    });
    let was = row.and_then(|i| r.links.get(i)).map_or(0, |l| l.value);
    // Engine point (wrong, CR 500.1): a creature that once attacked stays marked.
    let now = if attacked {
        was | seat
    } else if gx_state::mutant::on("last-attack-is-any-turn-before") {
        was
    } else {
        was & !seat
    };
    match row {
        _ if now == was => None,
        Some(i) if now == 0 => Some(Event::new(K::LinkClear, 0).with_c(i as u32)),
        _ => Some(
            Event::new(K::LinkSet, 0)
                .with_a(obj)
                .with_b(u32::from(link::LAST_ATTACKS) | u32::from(now) << 16),
        ),
    }
}
