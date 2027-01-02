//! `gx-core::replace::zone_redirect`: the zone replacements of M1P-8b (CR 614.1a,
//! 614.1c, 614.12, 113.6, 401.3, 701.20a, 701.24), the three filters and the
//! rewrite `gx_view::repl_index` names for them.
//!
//! - [`filter::ENTERING_OPPONENT_CREATURE`]: the object a move onto the
//!   battlefield makes is a creature as it would enter (face down included) and
//!   will be controlled by a player other than the entry's source's controller
//!   (`act::entering::grant::entering_info`, the one reading of an entering
//!   object's characteristics), so "creatures your opponents control enter
//!   tapped" reads the permanent as it would exist (CR 614.12).
//! - [`filter::SPELL_CARD`]: the moving object is an instant or sorcery card
//!   that is not a token or a copy of a spell, in whatever zone it moves from.
//! - [`filter::SELF_ANYWHERE`]: the moving object is the entry's source, in any
//!   zone (`repl_index::everywhere` lists the source wherever it is).
//! - [`filter::OPPONENT_CREATURE`] (sb-run16): the moving object is a creature,
//!   token or not, a player other than the entry's source's controller controls.
//! - [`routine::ZONE_REPL`]: [`TAPPED`] marks the entering move tapped; the
//!   shuffle forms send the move to the owner's library and add a `Shuffle` of
//!   that library after it, and [`REVEALED_SHUFFLED`] puts a `Reveal` of the
//!   object, to every seat, before it (CR 701.20a: the card is revealed where it
//!   is, before it moves and becomes a new object, CR 400.7).
//!
//! The shuffle is a marker row (`act::shuffle::marker`) after the move: phase 3
//! shuffles the library, also when a later replacement (CR 616.1, 903.9b) sends the
//! card elsewhere (CR 701.24c), drawing the order from the caller's chance source (CR 401.3, 701.24a).
//! Nothing here allocates.

use super::{
    Affected, ReplError, Rows, affected, controller_of, owner_of, result, slot_of, you_of,
};
use gx_state::event::emit::enter_face;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::Program;
use gx_view::derive::{Source, View};
use gx_view::repl_index::routine::SPELL_TO_HAND;
pub(super) use gx_view::repl_index::routine::{
    ATTACKING, LIBRARY_BOTTOM, LIBRARY_TOP, REVEALED_BOTTOM, REVEALED_SHUFFLED, REVEALED_TOP,
    SHUFFLED, TAPPED, UNTAPPED,
};
use gx_view::repl_index::{filter, routine};

/// Whether `ev` passes entry `e`'s affected filter when it is one of this
/// lane's; `None` leaves every other filter to the shared test.
#[inline(always)]
pub(super) fn affected_ok<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    e: &ReplEntry,
    (ev, staged): (&Event, &[Event]),
) -> Option<bool> {
    Some(match e.affected_filter {
        filter::SELF_ANYWHERE => {
            matches!(affected(ev), Affected::Obj(v) if v == e.source)
                && !(gx_state::mutant::on("zonerepl-battlefield-only") && !on_battlefield(g, e))
        }
        filter::SPELL_CARD => {
            let Affected::Obj(v) = affected(ev) else {
                return Some(false);
            };
            let Some(si) = slot_of(g, v) else {
                return Some(false);
            };
            let Some(s) = g.regions().slots.get(si).copied() else {
                return Some(false);
            };
            s.status & (status::TOKEN | status::COPY) == 0
                && prog.face(s.card, s.face).types & crate::exec::faces::SPELL_TYPES != 0
        }
        // sb-run16: "if a creature an opponent controls would die" (CR
        // 614.1a, 700.4), a token included.
        filter::OPPONENT_CREATURE => {
            matches!(affected(ev), Affected::Obj(v) if opponent_creature(g, ch, e, v))
        }
        filter::OPPONENT_OWNED_NONTOKEN_CREATURE => {
            matches!(affected(ev), Affected::Obj(v) if opponent_owned_nontoken_creature(g, ch, e, v))
        }
        filter::ENTERING_OPPONENT_CREATURE => {
            let you = if e.shield != gx_view::repl_index::NIL
                && e.source == u32::from(gx_state::event::SEAT_NONE)
            {
                super::filters::doer_of(g, ch, e)
            } else {
                you_of(g, ch, e)
            };
            let Some(you) = you else {
                return Some(false);
            };
            crate::act::entering::grant::entering_read(g, prog, ch, staged, ev)
                .is_some_and(|i| i.is_creature() && i.controller() != you)
        }
        filter::GRAVEYARD_OWNER => dredge_ok(g, e, ev, staged),
        filter::DRAWN_SELF => ev.event_kind() == Some(K::Draw) && ev.a == e.source,
        _ => return None,
    })
}

/// Whether object `v` is a creature controlled by a player other than entry
/// `e`'s source's controller, as it is now.
fn opponent_creature<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    e: &ReplEntry,
    v: u32,
) -> bool {
    let (Some(you), Some(seat), Some(si)) =
        (you_of(g, ch, e), controller_of(g, ch, v), slot_of(g, v))
    else {
        return false;
    };
    seat != you
        && gx_view::chars::get(ch, si)
            .is_some_and(|c| gx_view::chars::types(&c) & gx_view::trig_index::TYPE_CREATURE != 0)
}

/// Whether object `v` is a nontoken creature card owned by a player other than
/// entry `e`'s source's controller, as it is now (CR 614.1a, 614.6).
fn opponent_owned_nontoken_creature<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    e: &ReplEntry,
    v: u32,
) -> bool {
    let (Some(you), Some(si)) = (you_of(g, ch, e), slot_of(g, v)) else {
        return false;
    };
    let Some(s) = g.regions().slots.get(si).copied() else {
        return false;
    };
    s.owner() != you
        && s.status & (status::TOKEN | status::COPY) == 0
        && gx_view::chars::get(ch, si)
            .is_some_and(|c| gx_view::chars::types(&c) & gx_view::trig_index::TYPE_CREATURE != 0)
}

/// `ZONE_REPL` [`routine::UNDER_YOU`]: the entering permanent enters under the replacement's
/// controller's control instead (CR 614.1c, 616.1b).
pub(super) fn under_you<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    // Engine point (CR 614.1c, 616.1b, wrong): entering controller change is ignored.
    if gx_state::mutant::on("enter-under-you-ignored") {
        return Ok(0);
    }
    let Some(ctl) = super::filters::doer_of(g, ch, e) else {
        return Ok(0);
    };
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let moved = if ev.cause == Cause::Create as u8 {
        let patched = ev.flags() & gx_state::event::emit::CREATE_PATCH != 0;
        let ev = ev.with_seat(ctl);
        if patched {
            ev
        } else {
            ev.with_b((ev.b & 0x00FF_FFFF) | (u32::from(ctl) << 24))
        }
    } else {
        ev.with_c(zone::with_under(ev.c(), ctl))
    };
    if let Some(r) = rows.ev.get_mut(at) {
        *r = moved;
    }
    Ok(result::MODIFIED)
}

/// Runs `ZONE_REPL`'s `arg` on row `at`; returns the result bit.
pub(super) fn rewrite<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    arg: u16,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    if arg == TAPPED || arg == ATTACKING {
        let tapped = if ev.cause == Cause::Create as u8 {
            ev.with_flags(ev.flags() | enter_face::CREATE_TAPPED)
        } else {
            ev.with_b(ev.b | enter_face::TAPPED)
        };
        if let Some(r) = rows.ev.get_mut(at) {
            *r = tapped;
        }
        if arg == ATTACKING {
            crate::act::joins::arrive(g, rows, at)?;
        }
        return Ok(result::MODIFIED);
    }
    if arg == UNTAPPED {
        // Wrong engine (scenario mutant `ReplUntappedIgnored`): the tapped mark stays.
        if gx_state::mutant::on("repl-untapped-ignored") {
            return Ok(0);
        }
        let untapped = if ev.cause == Cause::Create as u8 {
            ev.with_flags(ev.flags() & !enter_face::CREATE_TAPPED)
        } else {
            ev.with_b(ev.b & !enter_face::TAPPED)
        };
        if let Some(r) = rows.ev.get_mut(at) {
            *r = untapped;
        }
        return Ok(result::MODIFIED);
    }
    if arg == SPELL_TO_HAND {
        // CR 702.27a: a bought-back spell goes to its owner's hand.
        let hand = u16::from(crate::exec::zone_code::HAND);
        return Ok(super::redirect_row(g, rows, at, &ev, hand, false));
    }
    if arg == routine::ON_ADVENTURE {
        // CR 716.3d: the move says why the card is exiled, for no other exile lets it be played.
        let exile = u16::from(crate::exec::zone_code::EXILE);
        let own = ev.with_b(ev.b | enter_face::ON_ADVENTURE);
        return Ok(super::redirect_row(g, rows, at, &own, exile, false));
    }
    if let Some(more) = routine::more_counters(routine::code(routine::ZONE_REPL, arg)) {
        // Engine point (CR 614.1c, wrong): it enters with none more.
        if !gx_state::mutant::on("enters-with-more-dropped") {
            crate::act::entering::own::more_counters(g, rows, (at, &ev), more)?;
        }
        return Ok(result::MODIFIED);
    }
    match arg {
        LIBRARY_TOP | LIBRARY_BOTTOM | REVEALED_BOTTOM | REVEALED_TOP => {
            to_an_end(g, rows, (at, &ev), arg)
        }
        SHUFFLED | REVEALED_SHUFFLED => shuffled_in(g, rows, (at, &ev), arg),
        _ => Ok(0),
    }
}

/// The move `ev`, which goes to `library` instead. A card put from there into a graveyard was never gone: the set that
/// collects the move doesn't take it, so the rest of a large mill doesn't move it again (CR 614.5).
fn back_in<G: EmitStore + ?Sized>(g: &mut G, n: usize, ev: &Event, library: u8) -> Event {
    let from = slot_of(g, ev.a).and_then(|si| g.regions().slots.get(si).map(|s| s.zone));
    let put = ev.cause == Cause::Mill as u8 || ev.cause == Cause::Effect as u8;
    // Engine point (CR 614.5): wrong, the card is one of those that moved, till it is the last one left.
    let again = n > 1 && gx_state::mutant::on("card-put-back-is-collected");
    if from == Some(library) && put && !again {
        ev.with_flags(ev.flags() | gx_state::event::emit::NO_COLLECT)
    } else {
        *ev
    }
}

/// Shuffles what the move `ev` at row `at` moves into its owner's library (CR 401.3, 701.24a).
fn shuffled_in<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    arg: u16,
) -> Result<u8, ReplError> {
    let owner = owner_of(g, ev.a).ok_or(ReplError::Staging)?;
    let library = gx_state::zone::library(usize::from(owner));
    let all = (1u32 << g.regions().n) - 1;
    if let Some(r) = rows.ev.get_mut(at) {
        *r = back_in(g, rows.n, ev, library).with_c(pack_dest(library, Pos::Top));
    }
    crate::act::entering::changed::drop_after(rows, at + 1);
    // CR 800.4a: a seat that has left has no library to shuffle (phase 3 skips it).
    rows.insert_child(at, crate::act::shuffle::marker(ev.batch, owner, ev.a))?;
    if arg == REVEALED_SHUFFLED {
        reveal_first(rows, (at, ev), all)?;
    }
    Ok(result::MODIFIED)
}

/// Puts a reveal of what row `at`, `ev`, moves in front of it: the move makes a new object (CR 400.7).
fn reveal_first(rows: &mut Rows<'_>, (at, ev): (usize, &Event), all: u32) -> Result<(), ReplError> {
    let reveal = Event::new(K::Reveal, ev.batch).with_a(ev.a).with_b(all);
    rows.insert_child(at, reveal)?;
    rows.ev.swap(at, at + 1);
    rows.applied.swap(at, at + 1);
    Ok(())
}

/// Sends the move `ev` at row `at` to the top or the bottom of the owner's library, with the marker of a card whose
/// owner may have to order it among others (CR 401.4; `act::placed`). A token has no place there (CR 111.7).
fn to_an_end<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    arg: u16,
) -> Result<u8, ReplError> {
    let owner = owner_of(g, ev.a).ok_or(ReplError::Staging)?;
    let library = zone::library(usize::from(owner));
    // Engine point (CR 614.1a, wrong): what goes on the bottom goes on top.
    let top =
        matches!(arg, LIBRARY_TOP | REVEALED_TOP) || gx_state::mutant::on("replaced-bottom-is-top");
    let end = if top { Pos::Top } else { Pos::Bottom };
    if let Some(r) = rows.ev.get_mut(at) {
        *r = back_in(g, rows.n, ev, library).with_c(pack_dest(library, end));
    }
    crate::act::entering::changed::drop_after(rows, at + 1);
    let is_token = slot_of(g, ev.a).and_then(|si| {
        g.regions()
            .slots
            .get(si)
            .map(|s| s.status & status::TOKEN != 0)
    });
    if is_token == Some(false) {
        rows.insert_child(at, crate::act::placed::marker(ev.batch, owner, ev.a))?;
    }
    if matches!(arg, REVEALED_BOTTOM | REVEALED_TOP) {
        let all = (1u32 << g.regions().n) - 1;
        reveal_first(rows, (at, ev), all)?;
    }
    Ok(result::MODIFIED)
}

/// Whether the source of entry `e` is on the battlefield now (the engine
/// point `zonerepl-battlefield-only` reads it).
fn on_battlefield<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry) -> bool {
    let n = g.regions().n;
    slot_of(g, e.source)
        .and_then(|si| g.regions().slots.get(si).map(|s| s.zone))
        .is_some_and(|z| z == zone::battlefield(n))
}

/// `filter::GRAVEYARD_OWNER` (CR 702.52a, 702.52b): owner's `Draw` while the
/// library holds at least N un-milled cards and the source is not yet returned.
fn dredge_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    e: &ReplEntry,
    ev: &Event,
    staged: &[Event],
) -> bool {
    let (Some(K::Draw), Affected::Seat(seat), Some(owner)) =
        (ev.event_kind(), affected(ev), owner_of(g, e.source))
    else {
        return false;
    };
    if (seat != owner && !gx_state::mutant::on("dredge-any-drawer"))
        || staged
            .iter()
            .any(|r| r.event_kind() == Some(K::ZoneMove) && r.a == e.source)
    {
        return false;
    }
    let n = gx_view::repl_index::everywhere::dredge_n(e.routine);
    let milled = staged
        .iter()
        .filter(|r| {
            // CR 121.2: a draw before this one takes a card too.
            r.event_kind() == Some(K::Draw) && r.seat() == seat
                || r.event_kind() == Some(K::ZoneMove)
                    && r.cause == Cause::Mill as u8
                    && owner_of(g, r.a) == Some(seat)
        })
        .count();
    let r = g.regions();
    let lib = zone::library(usize::from(seat));
    let lib = zone::cards_in(r.order, r.zones, r.index, r.slots, lib, r.n);
    lib.saturating_sub(milled) >= n || gx_state::mutant::on("dredge-ignores-library-size")
}

/// Next top card of `seat`'s library not yet staged to move in `rows`, past `wait` that go in a further batch.
pub(super) fn next_mill_card<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &Rows<'_>,
    (seat, mut wait): (u8, u32),
) -> Option<u32> {
    let r = g.regions();
    let lib = (zone::library(usize::from(seat)), r.n);
    for slot in zone::cards(r.order, r.zones, r.index, r.slots, lib) {
        let obj = ObjRef {
            slot,
            incarnation: r.slots.get(usize::from(slot))?.incarnation,
        }
        .to_u32();
        if !super::then::moves(rows, obj) {
            if wait == 0 {
                return Some(obj);
            }
            wait -= 1;
        }
    }
    None
}

/// Applies dredge (`ZONE_REPL` with `DREDGE | N`, CR 702.52a): replaces `Draw`
/// at `at` with N `Cause::Mill` moves (CR 701.17a) and the source's move to hand.
pub(super) fn apply_dredge<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let (seat, owner) = (ev.seat(), owner_of(g, e.source).ok_or(ReplError::Staging)?);
    let n = gx_view::repl_index::everywhere::dredge_n(e.routine);
    let gy = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
    let hand = pack_dest(zone::hand(usize::from(owner)), Pos::Top);
    let (mut wrote, mut last) = (0usize, at);
    while wrote < n
        && let Some(obj) = next_mill_card(g, rows, (seat, 0))
    {
        let mill = Event::zone_move(ev.batch, obj, gy, Cause::Mill);
        if wrote == 0 {
            if let Some(r) = rows.ev.get_mut(at) {
                *r = mill;
            }
        } else {
            rows.insert_child(last, mill)?;
            last += 1;
        }
        wrote += 1;
    }
    let ret = Event::zone_move(ev.batch, e.source, hand, Cause::Effect);
    if wrote == 0 {
        if let Some(r) = rows.ev.get_mut(at) {
            *r = ret;
        }
    } else {
        rows.insert_child(last, ret)?;
        last += 1;
    }
    if gx_state::mutant::on("dredge-draws-too") {
        rows.insert_child(last, ev)?;
    }
    Ok(result::INSTEAD)
}
