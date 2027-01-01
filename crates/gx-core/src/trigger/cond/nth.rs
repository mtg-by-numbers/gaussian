//! `gx-core::trigger::cond::nth`: "the Nth time this turn" (CR 603.2): the
//! [`cond::TALLY_NTH`] row, a this-turn tally read when the event is
//! observed.
//!
//! The tally read is the event's player's row for a draw, a spell cast and a
//! loss of life ("whenever an opponent draws their second card", "whenever a
//! player casts their first noncreature spell"), and the controller's for a life gain,
//! which only the controller's own can trigger; so is the count of a watch over batches, "one or
//! more cards you discard" (CR 603.2c). "The first noncreature spell of a turn" reads the sum of
//! every seat's row ([`tally::EVERY_SEAT`]). The events of one batch are
//! folded before any is observed, so a count that rises within the batch is
//! read back to what it was at this event (a draw's later draws, a gain's
//! later gains and losses).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::event_seat;
use crate::act::entering::create_owner;
use gx_prog::spell::{Cond, tally};
use gx_state::event::emit::CREATE_TOKEN;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::Cause;
use gx_view::derive::Program;

/// Whether tally `id` is read of the row's controller, and not of the player of event `ev`.
fn of_controller(prog: &dyn Program, id: u16, ev: Option<&Event>) -> bool {
    id == tally::LIFE_GAINED
        || tally::counts_batches(prog.history_watches(), id)
        // CR 603.2: the cards the controller cycles; the card discarded names no player.
        || ev.is_some_and(|e| {
            e.cause == Cause::Discard as u8 && e.event_kind() == Some(K::ZoneMove)
        })
        || gx_state::mutant::on("nth-draw-reads-controller")
}

/// Whether [`cond::LATER_DRAW`](gx_prog::spell::cond::LATER_DRAW) holds of the draw `ev` (CR 504.1,
/// 603.2): `later` events of its batch are done and counted already, and a card is drawn after
/// the one before it (CR 121.2).
pub(super) fn later_draw<G: EmitStore + ?Sized>(
    g: &mut G,
    c: &Cond,
    (ev, later): (&Event, &[Event]),
) -> bool {
    let seat = ev.seat();
    let own = crate::control::step::draws::in_own_step(g, seat);
    // Engine point (CR 504.1, wrong): the first card of the draw step is heard like any other.
    let own = own.filter(|_| !gx_state::mutant::on("later-draw-is-every-draw"));
    let first = own.is_some_and(|done| {
        let same = |l: &&Event| l.event_kind() == Some(K::Draw) && l.seat() == seat;
        let after = later.iter().filter(same).count();
        usize::from(done) <= after + 1
    });
    first == (c.cmp == gx_prog::filter::cmp::NE)
}

/// Whether the this-turn tally of `c`'s kind equals its value (for spells cast, compares with it as
/// `c.cmp` says: "other than your first" is 2 or more; CR 603.2): a
/// draw is one card (121.2), a cast one spell (601.2i), and life gained or
/// lost is the event's points (119.9, 119.3), so a first one (n = 1) holds
/// when the tally is this event's own amount, no earlier one's.
pub(super) fn tally_nth<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    ctl: u8,
    c: &Cond,
    seen: Option<(&Event, &[Event])>,
) -> bool {
    let ev = seen.map(|(e, _)| e);
    let later = seen.map_or(&[][..], |(_, l)| l);
    let Some(raw) = c.tally_id() else {
        return false;
    };
    let active = g.regions().turn_plan.active;
    // CR 102.1, 603.2: "during each of your turns" also asks whose turn it is;
    // "during each of their turns" asks it of the event's player. Engine
    // point: the flag ignored, any turn counts.
    if raw & tally::YOUR_TURN != 0
        && active != ctl
        && !gx_state::mutant::on("your-turn-flag-ignored")
    {
        return false;
    }
    // Engine point: "their own turn" asks nothing of the event's player.
    if raw & tally::EVENT_TURN != 0
        && !gx_state::mutant::on("first-life-loss-any-turn")
        && event_seat(g, v, ev) != Some(active)
    {
        return false;
    }
    let mut id = usize::from(raw & !(tally::YOUR_TURN | tally::EVENT_TURN | tally::EVERY_SEAT));
    // Engine point: "noncreature spells" read the all-spells tally.
    if id as u16 == tally::NONCREATURE_SPELLS_CAST
        && gx_state::mutant::on("nth-cast-counts-creatures")
    {
        id = usize::from(tally::CASTS);
    }
    let seat = if of_controller(prog, id as u16, ev) {
        ctl
    } else {
        let Some(s) = event_seat(g, v, ev) else {
            return false;
        };
        s
    };
    tally::assert_read(prog.tally_reads(), id as u16);
    // CR 603.2: "the first of a turn" adds up every seat's row, one that left the game included.
    // Engine point: the event's player's row alone.
    let every = match gx_state::mutant::on("nth-of-turn-counts-each-player") {
        true => 0,
        false => raw & tally::EVERY_SEAT,
    };
    let Some(counted) = crate::exec::tally::read(g, usize::from(seat), id as u16 | every) else {
        return false;
    };
    let counted = u16::try_from(counted).unwrap_or(u16::MAX);
    match id as u16 {
        // CR 121.2: cards are drawn one at a time, but a batch of draws is
        // folded before any is observed: the draws after this one are not
        // part of what came before it.
        tally::DRAWS => {
            let after = later
                .iter()
                .filter(|l| l.event_kind() == Some(K::Draw) && l.seat() == seat)
                .count();
            i64::from(counted) - after as i64 == i64::from(c.value)
        }
        tally::TOKENS_CREATED => {
            if gx_state::mutant::on("first-token-created-counts-every-batch") {
                return true;
            }
            if gx_state::mutant::on("nth-token-counts-whole-batch") {
                return i64::from(counted) == i64::from(c.value);
            }
            let after = later
                .iter()
                .filter(|l| {
                    l.event_kind() == Some(K::ZoneMove)
                        && l.cause == Cause::Create as u8
                        && l.flags() & CREATE_TOKEN != 0
                        && create_owner(l) == seat
                })
                .count();
            i64::from(counted) - after as i64 == i64::from(c.value)
        }
        tally::CASTS | tally::NONCREATURE_SPELLS_CAST | tally::INSTANT_SORCERY_SPELLS_CAST => {
            casts(counted, c)
        }
        // A spell of a watched kind (`edge::CAST`): one cast is one batch.
        watch if watch >= tally::WATCH_FROM => casts(counted, c),
        tally::LIFE_GAINED => first_of_batch(ev, later, K::GainLife, counted),
        tally::LIFE_LOST => first_of_batch(ev, later, K::LoseLife, counted),
        _ => false,
    }
}

/// Whether `counted` spells cast are the count `c` asks for: the Nth, or the Nth and each later one.
/// Engine point: the Nth alone.
fn casts(counted: u16, c: &Cond) -> bool {
    let cmp = match gx_state::mutant::on("later-spell-is-no-nth") {
        true => gx_prog::filter::cmp::EQ,
        false => c.cmp,
    };
    super::compare(i32::from(counted), cmp, c.value)
}

/// Whether `e` is the first life gain or loss (`kind`) of its player this
/// turn (CR 119.9, 119.3): a change of 0 is none, and the tally less the
/// changes after this one in its batch (two sources with lifelink dealing
/// damage together, CR 603.2, 120.3f; several losses at once, 120.3a) is this
/// event's own amount.
fn first_of_batch(ev: Option<&Event>, later: &[Event], kind: K, counted: u16) -> bool {
    ev.is_some_and(|e| {
        let after: u32 = later
            .iter()
            .filter(|l| l.event_kind() == Some(kind) && l.seat() == e.seat())
            .fold(0, |n, l| n.saturating_add(l.b));
        e.event_kind() == Some(kind)
            && e.b != 0
            && i64::from(counted) - i64::from(after) == i64::from(e.b.min(i32::MAX as u32))
    })
}
