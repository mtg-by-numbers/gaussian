//! `gx-core::control::combat::declared`: whom an attacker was declared to
//! attack, as declared and unchanged by a reselect or a removal from combat
//! (CR 508.7a, 506.4).
//!
//! The record is the facts word's `ATTACKED_SEAT` field ([`facts::ATTACKED_SEAT`]):
//! the declaration's batch writes it with a `Designate` of seat + 1 for each
//! attacker declared against a player (a planeswalker or battle is not a
//! player, CR 506.3, 508.1b; a creature that entered attacking was never
//! declared, CR 508.4). A reselect rewrites only the combat row's target and
//! a removal from combat leaves the word alone; the word survives a departure
//! in the last-known image (D-ARCH1) and a zone move starts a new object at 0.
//! The next combat phase's `StepBegin` clears every set field in one batch
//! ([`clear`]), and the readers answer "no" outside a combat phase (CR 511.3).

use gx_state::event::emit::{Regions, combat_flag, combat_role};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::facts;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use crate::control::step::{id, propose, stage};
use crate::control::{self, Ctx, FrameKind, GameStore, StepError};

/// Whether the turn plan's `cursor` is inside a combat phase, from its
/// beginning step to its end step (CR 506.1, 511.3).
pub(crate) const fn in_combat_phase(cursor: u8) -> bool {
    cursor >= id::BEGIN_COMBAT && cursor <= id::END_COMBAT
}

/// Whether `obj` is being declared as an attacker (CR 508.1): it is one of the attackers chosen for a
/// declaration that isn't complete, whose frame still stands. It is tapped then (CR 508.1f); a tap
/// after that, of an attacker with vigilance, finds no such frame.
#[cold]
#[inline(never)]
pub(crate) fn now<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> bool {
    // Engine point (CR 508.1f): wrong, any attacker counts as being declared.
    let done = !gx_state::mutant::on("attacker-is-always-being-declared");
    if done && !declaring(&g.regions()) {
        return false;
    }
    (0..super::n_rows(g)).any(|i| {
        super::row(g, i).is_some_and(|c| {
            c.obj == obj
                && c.flags & combat_flag::ENTERED == 0
                && super::is(g, &c, combat_role::ATTACKER)
        })
    })
}

/// Whether a declaration of attackers is in progress: its frame lies on the control stack.
fn declaring<B: ?Sized>(r: &Regions<'_, B>) -> bool {
    let frame = |at| control::frame_at(r.frames, r.control.used, at);
    let mut f = (r.control.depth != 0)
        .then(|| frame(r.control.top))
        .flatten();
    while let Some(x) = f {
        if x.kind == FrameKind::DeclareAttackers {
            return true;
        }
        f = frame(x.below).filter(|b| b.at < x.at);
    }
    false
}

/// The declaration's row for `obj`, declared against `target` (CR 508.1b): a
/// `Designate` of seat + 1, or `None` when `target` is not a player.
pub(super) fn designation(obj: u32, target: u32) -> Option<Event> {
    (target < crate::exec::SEAT_LIMIT).then(|| {
        Event::new(K::Designate, 0)
            .with_a(obj)
            .with_c(u32::from(facts::id::ATTACKED_SEAT) | (target + 1) << 8)
    })
}

/// The row of the declaration's memory for `obj`, declared against `target`
/// in the step whose turn plan counter is `step` (CR 508.1, 508.6;
/// [`crate::marks::link::ATTACKED_SEATS`]), or `None` when `target` is not a
/// player. The owner is the attacker, live as it is declared.
pub(super) fn memory(obj: u32, target: u32, step: u8) -> Option<Event> {
    (target < crate::exec::SEAT_LIMIT.min(8)).then(|| {
        let value = (1u32 << target) | u32::from(step) << 8;
        Event::new(K::LinkSet, 0)
            .with_a(obj)
            .with_b(u32::from(crate::marks::link::ATTACKED_SEATS) | value << 16)
    })
}

/// The row of `obj`, declared against `target`, for the players it attacked this turn
/// ([`crate::marks::link::ATTACKED_PLAYERS`]; CR 508.6): the ones before and this one. `None` when `target` is no
/// player (CR 508.1b) or is there already.
#[cold]
#[inline(never)]
pub(super) fn remembered<G: EmitStore + ?Sized>(g: &mut G, obj: u32, target: u32) -> Option<Event> {
    if target >= crate::exec::SEAT_LIMIT.min(8) {
        return None;
    }
    // Engine point (CR 508.6): wrong, only the last player it attacked is remembered.
    let was = if gx_state::mutant::on("only-the-last-attacked-player-counts") {
        0
    } else {
        crate::marks::attacked_players(g, obj)
    };
    let now = was | 1 << target;
    (now != was).then(|| {
        Event::new(K::LinkSet, 0)
            .with_a(obj)
            .with_b(u32::from(crate::marks::link::ATTACKED_PLAYERS) | u32::from(now) << 16)
    })
}

/// The seat plus 1 `attacker` was declared against, 0 for none, as the
/// facts word of slot `si` holds it while a combat phase runs (CR 511.3);
/// the filter candidate's high nibble ([`gx_prog::filter::defender::declared`]).
pub(crate) fn declared_bits<B: ?Sized>(r: &Regions<'_, B>, si: usize) -> u8 {
    if !in_combat_phase(r.turn_plan.cursor) {
        return 0;
    }
    // Engine point (CR 508.7a): wrong, a creature removed from combat no longer
    // counts as having attacked the player it was declared against.
    if gx_state::mutant::on("attacked-cleared-on-removal")
        && r.slots
            .get(si)
            .is_some_and(|s| s.status & gx_state::zone::status::ATTACKING == 0)
    {
        return 0;
    }
    r.facts
        .get(si)
        .map_or(0, |&w| facts::get(w, facts::ATTACKED_SEAT) as u8)
}

/// The seat `obj` was declared to attack this combat (CR 508.7a), live or
/// departed (its last-known facts), `None` when it was not declared against a
/// player. Not a combat-phase test: see [`attacked_player_this_combat`].
pub fn declared_defender<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    obj: u32,
) -> Option<u8> {
    let w = crate::facts::of(g, None, obj);
    match facts::get(w, facts::ATTACKED_SEAT) {
        0 => None,
        s => Some(s as u8 - 1),
    }
}

/// Whether `obj` attacked player `seat` this combat as declared (CR 508.7a),
/// whatever a reselect or a removal from combat did since (CR 506.4); false
/// outside a combat phase, whose end ends "this combat" (CR 511.3).
pub fn attacked_player_this_combat<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    obj: u32,
    seat: u8,
) -> bool {
    in_combat_phase(g.regions().turn_plan.cursor) && declared_defender(g, obj) == Some(seat)
}

/// A new combat phase begins (CR 507.1, 511.3): every object's declared
/// defender is cleared, one `Undesignate` each, in slot order, through
/// `act`. Skipped at one flag test when no attacker was declared since the
/// last clear; the walk stops at the store's slot high-water mark.
pub(crate) fn clear<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    if !super::any_attacker(cx.g) {
        return Ok(());
    }
    let cap = cx.env.staged.len();
    let (mut from, mut k) = (0usize, 0usize);
    loop {
        let found = {
            let r = cx.g.regions();
            let high = usize::from(r.header.slot_high).min(r.facts.len());
            (from..high)
                .find(|&j| {
                    r.facts
                        .get(j)
                        .is_some_and(|&w| facts::get(w, facts::ATTACKED_SEAT) != 0)
                })
                .map(|j| (j, r.slots.get(j).map_or(0, |s| s.incarnation)))
        };
        let Some((j, incarnation)) = found else {
            break;
        };
        let o = ObjRef {
            slot: j as u16,
            incarnation,
        };
        let ev = Event::new(K::Undesignate, 0)
            .with_a(o.to_u32())
            .with_c(u32::from(facts::id::ATTACKED_SEAT));
        stage(cx, k, ev)?;
        k += 1;
        from = j + 1;
        if k == cap {
            propose(cx, at, k)?;
            k = 0;
        }
    }
    propose(cx, at, k)?;
    Ok(())
}
