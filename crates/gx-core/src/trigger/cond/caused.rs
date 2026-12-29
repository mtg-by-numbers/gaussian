//! [`cond::CAUSED`](gx_prog::spell::cond::CAUSED): "whenever a spell or ability you control
//! counters a spell", "whenever a white instant or sorcery spell causes you to gain life" (CR 603.2,
//! 608.2). What causes the event is what `control::cause` says as it occurs.
//!
//! Cost: a walk of the control stack for an event of the row's kind, and one filter test; nothing for a
//! game with no such row.

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{Cond, cond, seat};
use gx_state::event::emit::asked_for_own_cost;
use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Program, View};

use crate::control::cause;
use crate::trigger::program::seat_ok;

/// Whether a spell or ability that row `c`, of an ability controlled by `ctl`, describes causes `ev`.
#[cold]
#[inline(never)]
pub(super) fn holds<G: EmitStore + ?Sized>(
    (g, v, prog): (&mut G, &View<'_>, &dyn Program),
    c: &Cond,
    (cx, ctl): (&FilterCx, u8),
    ev: &Event,
) -> bool {
    // Engine point (CR 603.2, 704.3): wrong, an event nothing causes is heard too.
    if gx_state::mutant::on("caused-hears-every-event") {
        return true;
    }
    // CR 305.4, 701.18a: a land that is played is not put onto the battlefield by what lets its player play
    // it, a spell that resolves too. Engine point: wrong, it is.
    if ev.kind == EventKind::ZoneMove as u8
        && ev.cause == zone::Cause::Play as u8
        && !gx_state::mutant::on("played-land-is-put")
    {
        return false;
    }
    // CR 305.4, 610.3: "without being played" asks for no cause: a land comes back as a duration ends, too.
    // Engine point: wrong, it does.
    if c.value & cond::CAUSED_UNPLAYED != 0 && !gx_state::mutant::on("unplayed-land-has-a-cause") {
        return true;
    }
    let who = (c.value & cond::CAUSED_BY) as u8;
    // CR 601.2h, 602.2b: what a player would give for a cost of their own is caused by the spell or ability with
    // that cost, which has no frame yet.
    let by = if asked_for_own_cost(ev) {
        crate::replace::source_controller(g, v, ev.a).map(|seat| cause::Cause { seat, obj: 0 })
    } else {
        cause::now(g, v)
    };
    // CR 614.6, 109.5: "shuffle it into its owner's library instead" is what an ability of the object does,
    // whatever moved it, a state-based action too. A spell that says so of itself is the cause already.
    let instead = crate::act::shuffle::replaced(ev)
        .filter(|&card| card == 0 || by.is_none_or(|by| by.obj != card));
    // Engine point (CR 614.6): wrong, only what moved the object is a cause.
    if let Some(card) = instead
        && c.value & cond::CAUSED_IS == 0
        && !gx_state::mutant::on("replacing-shuffle-is-uncaused")
    {
        let of = crate::replace::source_controller(g, v, card).unwrap_or(ev.seat());
        if by_whom(who, of, (ev, ctl)) {
            return true;
        }
    }
    let Some(by) = by else {
        return false;
    };
    by_whom(who, by.seat, (ev, ctl))
        && (c.value & cond::CAUSED_IS == 0 || is((g, v, prog), c, cx, by.obj))
}

/// Whether `of`, who controls the cause of `ev`, is whom an ability controlled by `ctl` asks for.
fn by_whom(who: u8, of: u8, (ev, ctl): (&Event, u8)) -> bool {
    match who {
        seat::ANY | seat::YOU | seat::OPPONENT => seat_ok(who, of, ctl),
        // Engine point (CR 603.2): wrong, "its controller" is any player.
        _ => ev.seat() == of || gx_state::mutant::on("caused-by-another-player"),
    }
}

/// Whether the cause `obj` is on the stack and passes the row's filter: a mana ability is not.
fn is<G: EmitStore + ?Sized>(
    (g, v, prog): (&mut G, &View<'_>, &dyn Program),
    c: &Cond,
    cx: &FilterCx,
    obj: u32,
) -> bool {
    let r = g.regions();
    let Some(si) = store::resolve(r.slots, ObjRef::from_u32(obj)).map(usize::from) else {
        return false;
    };
    chars::get(v, si).is_some_and(|e| {
        let of = chars::candidate(prog, &e, obj, &c.filter, r.slots.get(si));
        pf::test(&c.filter, &of, cx)
    })
}
