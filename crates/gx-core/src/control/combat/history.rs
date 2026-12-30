//! `gx-core::control::combat::history`: what a creature did in combat, kept for the turn, for the filters that ask
//! ([`atom::COMBAT_HISTORY`](gx_prog::filter::atom::COMBAT_HISTORY), CR 508.1, 509.1g, 509.1h).
//!
//! | Mark | Holds | Program flag |
//! |---|---|---|
//! | [`done::BLOCKED`], [`done::WAS_BLOCKED`] | that it blocked, or became blocked, this turn | `side::DONE_THIS_TURN` |
//! | [`link::BLOCKED_PAIR`] | each attacker it blocked, an id for each combat phase | `side::COMBAT_HISTORY` |
//! | [`link::COMBAT_PHASES`] | the last combat phase it attacked in, and blocked in | `side::COMBAT_HISTORY` |
//!
//! Only a declaration writes the last two: a creature put onto the battlefield attacking or blocking never
//! attacked or blocked (CR 508.4, 509.4). A mark stays when the creature leaves combat (CR 506.4) or changes
//! controller, and is of that object alone (CR 400.7). An ordinary program pays one test of its flags a
//! declaration.
//!
//! Design: [03-events-journal.md](../../../../../docs/hld/03-events-journal.md).

use gx_prog::filter::atom::{combat_history as word, worn};
use gx_prog::filter::{Candidate, FilterCx};
use gx_prog::side;
use gx_state::event::emit::{LINK_BY_VALUE, Regions, combat_at, combat_flag, combat_role};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::{Ctx, GameStore, StepError};
use crate::marks::{done, link, link_value, used_rows};
use crate::trigger::link::tag;

/// Whether the program `flags` ask for the marks of table `table`.
const fn asks(flags: u32, table: u8) -> bool {
    flags & side::flag(table) != 0
}

/// The number of the combat phase that is on, or was last on, this turn (CR 506.1), 0 for none.
fn phase<B: ?Sized>(r: &Regions<'_, B>) -> u8 {
    (r.combat.get(combat_at::PHASE_IX).copied()).unwrap_or(0)
}

/// The id of the pairs of combat phase `phase`, `None` for one past the last.
fn pairs_of(phase: u8) -> Option<u16> {
    let id = link::BLOCKED_PAIR.0 + u16::from(phase).checked_sub(1)?;
    (id <= link::BLOCKED_PAIR.1).then_some(id)
}

/// What the game stops with in a combat phase past the last that has an id.
const PAST_THE_LAST: StepError = StepError::Stall(CapacityExceeded {
    what: Capacity::Links,
    need: 1,
    free: 0,
});

/// Writes `ev`, a mark, in a batch of its own.
fn write<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ev: &Event,
) -> Result<(), StepError> {
    let batch = cx.batch()?;
    cx.emit_with(&Event { batch, ..*ev }, &[]).map(|_| ())
}

/// The [`link::COMBAT_PHASES`] row of `obj` with `phase` in the byte from bit `shift` on.
fn phases_row<G: EmitStore + ?Sized>(g: &mut G, obj: u32, phase: u8, shift: u32) -> Event {
    let was = link_value(g, obj, link::COMBAT_PHASES) & !(0xFF << shift);
    let now = was | u16::from(phase) << shift;
    Event::new(K::LinkSet, 0)
        .with_a(obj)
        .with_b(u32::from(link::COMBAT_PHASES) | u32::from(now) << 16)
}

/// Notes each creature declared as an attacker (CR 508.1).
pub(super) fn attacked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    if asks(cx.env.derive.prog.side_flags(), side::COMBAT_HISTORY) {
        note_attackers(cx)?;
    }
    Ok(())
}

#[cold]
#[inline(never)]
fn note_attackers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let now = phase(&cx.g.regions());
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        if super::is(cx.g, &c, combat_role::ATTACKER) && c.flags & combat_flag::ENTERED == 0 {
            let ev = phases_row(cx.g, c.obj, now, 0);
            write(cx, &ev)?;
        }
    }
    Ok(())
}

/// Notes what every declared block says, once all defending players have declared (CR 509.1).
pub(super) fn blocked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let flags = cx.env.derive.prog.side_flags();
    if asks(flags, side::DONE_THIS_TURN) {
        note_sides(cx)?;
    }
    if asks(flags, side::COMBAT_HISTORY) {
        note_pairs(cx)?;
    }
    Ok(())
}

/// Notes on each creature that it blocked, or that it became blocked, this turn (CR 509.1g, 509.1h).
#[cold]
#[inline(never)]
fn note_sides<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        let bit = if super::is(cx.g, &c, combat_role::BLOCKER)
            && c.flags & combat_flag::ENTERED == 0
        {
            done::BLOCKED
        } else if super::is(cx.g, &c, combat_role::ATTACKER) && c.flags & combat_flag::BLOCKED != 0
        {
            done::WAS_BLOCKED
        } else {
            continue;
        };
        if let Some(ev) = done::add(cx.g, c.obj, bit) {
            write(cx, &ev)?;
        }
    }
    Ok(())
}

/// Notes each declared pair of a blocker and an attacker, and the phase in which each blocker blocked.
#[cold]
#[inline(never)]
fn note_pairs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let now = phase(&cx.g.regions());
    for p in 0..super::n_pairs(cx.g) {
        let Some(pr) = super::pair(cx.g, p) else {
            continue;
        };
        let (Some(b), Some(a)) = (
            super::row(cx.g, usize::from(pr.blocker)),
            super::row(cx.g, usize::from(pr.attacker)),
        ) else {
            continue;
        };
        if b.flags & combat_flag::ENTERED != 0 || !super::is(cx.g, &b, combat_role::BLOCKER) {
            continue;
        }
        // A combat phase past the last id has no row to take: the game stops and says so.
        let id = pairs_of(now).ok_or(PAST_THE_LAST)?;
        let pair = Event::new(K::LinkSet, 0)
            .with_a(b.obj)
            .with_b(u32::from(id) | u32::from(tag(a.obj)) << 16)
            .with_cause(LINK_BY_VALUE);
        write(cx, &pair)?;
        let ev = phases_row(cx.g, b.obj, now, 8);
        write(cx, &ev)?;
    }
    Ok(())
}

/// The row that notes that an effect made attacker `obj` a blocked creature (CR 509.1h), for a program with the
/// `flags` of one that asks.
pub(crate) fn made_blocked<G: EmitStore + ?Sized>(
    g: &mut G,
    flags: u32,
    obj: u32,
) -> Option<Event> {
    if !asks(flags, side::DONE_THIS_TURN) {
        return None;
    }
    done::add(g, obj, done::WAS_BLOCKED)
}

/// Sets [`worn::COMBAT_HISTORY`] of the candidate `cand` when it did what `value`, a [`word`], names.
#[cold]
#[inline(never)]
pub(crate) fn fill<B: ?Sized>(
    c: &mut Candidate,
    value: i16,
    r: &Regions<'_, B>,
    cx: &FilterCx,
    cand: u32,
) {
    let with = match value & word::WITH {
        word::ANY => {
            if alone(value, r, cand) {
                c.worn |= worn::COMBAT_HISTORY;
            }
            return;
        }
        word::SOURCE => cx.source,
        word::EVENT_OBJECT => cx.event_object,
        _ => {
            let i = ((value >> word::TARGET_SHIFT) & 3) as usize;
            cx.targets.get(i).copied().unwrap_or(0)
        }
    };
    if with == 0 || cand == 0 {
        return;
    }
    let ids = if value & word::THIS_COMBAT == 0 || any_combat() {
        link::BLOCKED_PAIR
    } else {
        let Some(id) = pairs_of(phase(r)) else {
            return;
        };
        (id, id)
    };
    let sides = value & (word::BLOCKED | word::WAS_BLOCKED);
    // Engine point (CR 509.1g): wrong, the pair is read the other way round.
    let sides = if gx_state::mutant::on("blocked-pair-reversed") {
        sides ^ (word::BLOCKED | word::WAS_BLOCKED)
    } else {
        sides
    };
    let pair = |by: u32, of: u32| {
        used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .any(|l| (ids.0..=ids.1).contains(&l.link) && l.owner == by && l.value == tag(of))
    };
    if sides & word::BLOCKED != 0 && pair(cand, with)
        || sides & word::WAS_BLOCKED != 0 && pair(with, cand)
    {
        c.worn |= worn::COMBAT_HISTORY;
    }
}

/// Engine point (CR 506.1): wrong, any combat of the turn is this one.
pub(crate) fn any_combat() -> bool {
    gx_state::mutant::on("this-combat-is-this-turn")
}

/// Whether `cand` attacked, blocked, enlisted, or was put into a graveyard, as `value` asks,
/// in the combat phase that is on.
fn alone<B: ?Sized>(value: i16, r: &Regions<'_, B>, cand: u32) -> bool {
    let in_combat = super::declared::in_combat_phase(r.turn_plan.cursor);
    if value & word::ENLISTED != 0 && enlisted_this_combat(r, cand, in_combat) {
        return true;
    }
    let now = phase(r);
    let row = used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .find(|l| l.link == link::COMBAT_PHASES && l.owner == cand);
    let [attacked, blocked] = row.map_or([0, 0], |l| l.value.to_le_bytes());
    let on = |p: u8| p != 0 && (p == now || any_combat());
    if value & word::PUT_IN_YARD != 0
        && !gx_state::mutant::on("put-in-yard-this-combat-unread")
        && (in_combat || any_combat())
        && on(attacked)
        && in_yard(r, cand)
    {
        return true;
    }
    // On a card in a graveyard the low byte holds its arrival phase (`PUT_IN_YARD`), not an attack.
    value & word::ATTACKED != 0 && on(attacked) && !in_yard(r, cand)
        || value & word::BLOCKED != 0 && on(blocked)
}

/// Whether `cand` enlisted a creature in the combat phase that is on (CR 702.154c).
fn enlisted_this_combat<B: ?Sized>(r: &Regions<'_, B>, cand: u32, in_combat: bool) -> bool {
    // Engine point (CR 702.154c): wrong, no creature counts as having enlisted.
    if gx_state::mutant::on("enlisted-this-combat-unread") {
        return false;
    }
    // Engine point (CR 702.154c): wrong, any creature counts as having enlisted.
    if gx_state::mutant::on("enlisted-this-combat-is-any-attacker") {
        return true;
    }
    (in_combat || any_combat())
        && used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .any(|l| l.link == link::ENLISTED_BY && l.value == tag(cand))
}

/// Whether `cand` is a live card in a graveyard (CR 404.1).
fn in_yard<B: ?Sized>(r: &Regions<'_, B>, cand: u32) -> bool {
    use gx_state::store::{ObjRef, resolve};
    use gx_state::zone::{ZoneKind, kind};
    resolve(r.slots, ObjRef::from_u32(cand))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| kind(s.zone, r.n) == ZoneKind::Graveyard)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CR 506.1: each combat phase of a turn has pairs of its own, and one past the last id has none, so the
    /// game stops there instead of reading another phase's.
    #[test]
    fn a_combat_phase_past_the_last_id_has_no_pairs() {
        let last = (link::BLOCKED_PAIR.1 - link::BLOCKED_PAIR.0 + 1) as u8;
        let ids: [Option<u16>; 3] = [pairs_of(1), pairs_of(last), pairs_of(last + 1)];
        assert_eq!(
            ids,
            [Some(link::BLOCKED_PAIR.0), Some(link::BLOCKED_PAIR.1), None]
        );
        assert_eq!(pairs_of(0), None);
    }
}
