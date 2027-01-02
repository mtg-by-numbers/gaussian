//! `gx-core::replace::qual`: the qualifier row test of the probe (07
//! "Algorithms": `qual_test`; CR 614.4, 615.1).

use super::{Bits, EMPTY, ReplIndex, filter, repl_index, slot_of, unpack_dest, you_of};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::zone;
use gx_view::derive::View;
use gx_view::repl_index::qual;

/// Whether `ev` passes entry `e`'s qualifier row: cause, from-zone and
/// to-zone masks for a `ZoneMove`, the cause alone otherwise, and a kind's
/// own row ([`qual::COMBAT`]: the row's combat-damage flag). A
/// regeneration shield never hears a destruction that can't be regenerated
/// (CR 701.19c, [`super::regen::shield_may_apply`]).
// It has one caller, on the path of every replacement that is asked: called out of line it costs 0.6% of `replace_choice`.
#[inline(always)]
pub(super) fn qual_ok<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry, ev: &Event) -> bool {
    if !super::regen::shield_may_apply(g, e, ev) {
        return false;
    }
    // Engine point (CR 614.17d): a "can't" effect of another permanent is not
    // read for a permanent entering the battlefield.
    // Or (CR 614.17): wrong, no "can't" effect is read.
    if e.class() == gx_view::repl_index::class::CANT && gx_state::mutant::on("cant-ignored") {
        return false;
    }
    if e.class() == gx_view::repl_index::class::CANT
        && ev.event_kind() == Some(K::ZoneMove)
        && gx_state::mutant::on("cant-enter-ignored")
    {
        return false;
    }
    // Engine point (CR 701.28g): wrong, a "can't transform" effect does not
    // stop a convert.
    if e.class() == gx_view::repl_index::class::CANT
        && ev.event_kind() == Some(K::SetFace)
        && ev.cause == gx_state::event::emit::face_change::CONVERT
        && gx_state::mutant::on("convert-ignores-cant-transform")
    {
        return false;
    }
    if e.qualifier == qual::ANY {
        return true;
    }
    // CR 608.2b, 702.88a: a spell removed without resolving (its move's `b`
    // is nonzero, `control::resolve::finish`) is not one that resolves.
    if e.qualifier == gx_view::repl_index::rebound::RESOLVED && ev.b != 0 {
        return false;
    }
    if let Some(r) = super::damage_amount::noncombat(e, ev) {
        return r;
    }
    if ev.event_kind() != Some(K::ZoneMove) {
        return own_row_ok(g, e, ev);
    }
    if e.qualifier == qual::UNCYCLED {
        // Engine point (CR 702.29a, wrong): what the discard pays for is not read.
        return ev.cause != zone::Cause::Discard as u8
            || ev.flags() & gx_state::event::emit::CYCLED == 0
            || gx_state::mutant::on("cycled-card-is-a-card-discarded");
    }
    if e.qualifier == qual::CREATED_FIRST {
        return super::copy_host::first(g, e, ev);
    }
    if matches!(e.qualifier, qual::UNCAST | qual::UNCAST_CARD) {
        return uncast(g, ev, e.qualifier == qual::UNCAST_CARD);
    }
    let from = slot_of(g, ev.a).map_or(zone::NONE, |si| {
        g.regions().slots.get(si).map_or(zone::NONE, |s| s.zone)
    });
    let n = g.regions().n;
    let (fk, tk) = (zone::kind(from, n), zone::kind(unpack_dest(ev.c()).0, n));
    if let Some(r) = from_row(e.qualifier, fk) {
        return r;
    }
    if e.qualifier == qual::FROM_EXILE {
        return from_exile(g, ev, fk);
    }
    qual::test(e.qualifier, ev.cause, fk, tk)
}

/// [`qual_ok`] of an event that is no `ZoneMove`: a kind's own row, else the
/// cause.
#[inline]
fn own_row_ok<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry, ev: &Event) -> bool {
    if e.qualifier == qual::COMBAT {
        return ev.event_kind() == Some(K::DamageDealt)
            && ev.flags() & gx_state::event::emit::DEALT_COMBAT != 0;
    }
    // "Would win the game" (CR 104.2b, 101.2): a `GameOver` row. Its
    // affected filter is tested against the event's winner mask by
    // `super::affected_ok`, never a cause.
    if e.qualifier == qual::WON {
        return ev.event_kind() == Some(K::GameOver);
    }
    if let Some(r) = skip_step_ok(e.qualifier, ev) {
        return r;
    }
    // "If you would get one or more {E}" (CR 107.14, 122.1): a seat counter
    // row of the energy id, never an object's counter or another seat counter.
    if e.qualifier == gx_view::repl_index::energy::QUAL {
        return ev.event_kind() == Some(K::AddCounters)
            && ev.a == 0
            // Engine point (CR 122.1): any seat counter is heard, not just energy.
            && ((ev.c() & 0xff) as u8 == gx_state::event::counter::ENERGY
                || gx_state::mutant::on("energy-repl-hears-any-seat-counter"))
            && ev.c() >> 8 != 0;
    }
    if matches!(e.qualifier, qual::PUT_COUNTERS | qual::PUT_BY_EFFECT) {
        return super::put_counters::qual_ok(g, e, ev);
    }
    if e.qualifier == qual::SUSPECTED {
        return suspects(ev);
    }
    let cause = 1u32.checked_shl(ev.cause.into()).unwrap_or(0);
    match qual::row(e.qualifier) {
        Some(r) => r.causes & cause != 0,
        None if e.qualifier == qual::LATER_DRAW => {
            ev.event_kind() == Some(K::Draw) && super::drawn::later(g, ev)
        }
        None if is_about(e.qualifier) => {
            // Engine point (CR 614.1a): wrong, whichever action it is.
            let any = gx_state::mutant::on("keyword-action-of-any-kind");
            super::drawn::is_about_to(ev) && (any || ev.c() & 0xFF == u32::from(e.qualifier))
        }
        None if e.qualifier == qual::DRAWN_BEFORE => {
            ev.event_kind() == Some(K::Draw) && super::drawn::after_one(g, ev)
        }
        None if e.qualifier == qual::EXTRA_TURN => {
            // Engine point (CR 614.10, wrong): an extra turn is a turn like any other.
            ev.event_kind() == Some(K::TurnBegin)
                && ev.flags() & crate::control::turn::flag::EXTRA != 0
                && !gx_state::mutant::on("extra-turn-is-any-turn")
        }
        None => super::chance::qual_ok(e.qualifier, ev),
    }
}

/// Whether the qualifier `q` is of what is about to be done.
#[inline]
fn is_about(q: u8) -> bool {
    (qual::EXPLORES..=qual::SCRIES).contains(&q) || q == qual::DRAWS
}

/// Whether `ev` is a permanent becoming suspected (CR 701.60a).
pub(super) fn suspects(ev: &Event) -> bool {
    ev.event_kind() == Some(K::Designate)
        && ev.a != 0
        && ev.c() & 0xff == u32::from(gx_state::facts::id::SUSPECTED)
}

/// Whether `ev` passes a `StepBegin` skip qualifier (`qual::STEP_BASE..=STEP_LAST`),
/// or `None` for any other qualifier (CR 614.10).
fn skip_step_ok(q: u8, ev: &Event) -> Option<bool> {
    if !(qual::STEP_BASE..=qual::STEP_LAST).contains(&q) {
        return None;
    }
    let want = u32::from(q - qual::STEP_BASE);
    let step_ok = if gx_state::mutant::on("skip-step-ignores-which-step") {
        if want == 0 {
            ev.c() == 11
        } else {
            ev.c() == want || ev.c() == 0
        }
    } else {
        ev.c() == want
    };
    Some(ev.event_kind() == Some(K::StepBegin) && step_ok)
}

/// Whether what the move `ev` puts onto the battlefield wasn't cast (CR 601.2, 707.10): a new token, the
/// copy of a spell, or anything that comes from another zone than the stack. With `card` it is a card.
/// It reads the mark of a copy, so the copy of a card that was itself cast (CR 707.12) counts as not cast:
/// no program casts such a copy of a creature card today. One that does must have this read the cast.
#[cold]
#[inline(never)]
fn uncast<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, card: bool) -> bool {
    // Engine point (CR 601.2, wrong): what was cast is taken for what wasn't.
    if gx_state::mutant::on("uncast-unread") {
        return true;
    }
    // Engine point (CR 111.1, wrong): a token is taken for a card.
    let card = card && !gx_state::mutant::on("uncast-card-any-object");
    if ev.cause == zone::Cause::Create as u8 {
        return !card;
    }
    let r = g.regions();
    let slot = gx_state::store::ObjRef::from_u32(ev.a).slot;
    r.slots.get(usize::from(slot)).is_some_and(|s| {
        s.zone != zone::stack(r.n) || (!card && s.status & zone::status::COPY != 0)
    })
}

/// Whether what the move `ev` from `from` puts onto the battlefield comes from exile, or was cast from there (CR
/// 400.7, 601.2a). The copy of a spell wasn't cast (CR 707.10): it does not have the fact.
#[cold]
#[inline(never)]
fn from_exile<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, from: zone::ZoneKind) -> bool {
    use gx_state::facts;
    if ev.cause == zone::Cause::Create as u8 {
        return false;
    }
    if from == zone::ZoneKind::Exile {
        return true;
    }
    // Engine point (CR 601.2a, wrong): a spell cast from exile comes from the stack alone.
    if from != zone::ZoneKind::Stack || gx_state::mutant::on("cast-from-exile-is-not-from-exile") {
        return false;
    }
    let slot = gx_state::store::ObjRef::from_u32(ev.a).slot;
    let exile = u32::from(crate::exec::zone_code::EXILE) + 1;
    let word = g.regions().facts.get(usize::from(slot));
    word.is_some_and(|&w| facts::get(w, facts::ZONE) as u32 == exile)
}

/// The candidates `cand` of `ev` that may be chosen now: all of them, but for a
/// destruction and a mill ([`outer_first`]).
#[inline(always)]
pub(super) fn settled(idx: &ReplIndex<'_>, kind: K, ev: &Event, cand: Bits) -> Bits {
    if kind == K::ZoneMove && ev.cause == zone::Cause::Destroy as u8 {
        return outer_first(idx, cand, qual::DESTROYED);
    }
    if kind == K::ZoneMove && ev.cause == zone::Cause::Mill as u8 {
        return outer_first(idx, cand, qual::MILLED);
    }
    cand
}

/// The candidates `cand` of a destruction or a mill that may be chosen now. The row is
/// two events in one: the destruction, or the mill, and the move to the graveyard contained
/// in it (CR 701.8a, 701.17a). An effect on the move can't be chosen while one on the
/// outer event (its qualifier `of`; [`qual::DESTROYED`]: regeneration, umbra armor, a shield
/// counter) is still to be (CR 616.1g, 614.8). "Can't" effects never wait
/// (CR 614.17c).
fn outer_first(idx: &ReplIndex<'_>, cand: Bits, of: u8) -> Bits {
    let (mut now, mut outer) = (EMPTY, false);
    let mut m = cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let e = idx.entry(i);
        let whole = e.qualifier == of;
        outer |= whole;
        if whole || e.class() == repl_index::class::CANT {
            repl_index::insert(&mut now, i);
        }
    }
    // Engine point (CR 616.1g): the effects on the move are offered beside
    // those on the destruction.
    if outer && !gx_state::mutant::on("contained-move-offered") {
        now
    } else {
        cand
    }
}

/// A "can't enter" row that names the zone the card comes from (CR 614.17d):
/// whether the move comes from it, `None` for any other qualifier.
fn from_row(q: u8, from: zone::ZoneKind) -> Option<bool> {
    use gx_view::repl_index::rebound::{FROM_GRAVEYARD, FROM_LIBRARY};
    let want = match q {
        FROM_GRAVEYARD => zone::ZoneKind::Graveyard,
        FROM_LIBRARY => zone::ZoneKind::Library,
        _ => return None,
    };
    // Engine point (CR 614.17d): the zone a "can't enter" names is not read.
    Some(from == want || gx_state::mutant::on("cant-enter-from-any-zone"))
}

/// Whether a "would win the game" entry hears `ev` (CR 104.2b, 101.2): the
/// event is a `GameOver` whose winner seat mask (its `b`, the seats that
/// win; empty for a draw) intersects the seats the entry's affected filter
/// names, `YOU` the source's controller and `OPPONENT` every other seat.
/// None hears a win its winners' opponents gave by all leaving (CR 104.2a:
/// it overrides every effect).
#[cold]
#[inline(never)]
pub(super) fn win_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    e: &ReplEntry,
    ev: &Event,
) -> bool {
    if ev.event_kind() != Some(K::GameOver) {
        return false;
    }
    let seats = g.regions().n;
    let all = if seats >= 32 {
        u32::MAX
    } else {
        (1u32 << seats) - 1
    };
    let named = match e.affected_filter {
        filter::ANY => all,
        f @ (filter::YOU | filter::OPPONENT) => {
            let Some(you) = you_of(g, ch, e) else {
                return false;
            };
            let mine = 1u32.checked_shl(u32::from(you)).unwrap_or(0);
            if f == filter::YOU { mine } else { all & !mine }
        }
        _ => return false,
    };
    ev.b & named != 0 && !opponents_left(g, all & !ev.b)
}

/// Whether every seat of mask `others` has left the game. Engine point
/// `cant-win-stops-last-seat` (CR 104.2a): wrong, the entry hears that win.
fn opponents_left<G: EmitStore + ?Sized>(g: &mut G, others: u32) -> bool {
    !gx_state::mutant::on("cant-win-stops-last-seat")
        && (0..8u8)
            .filter(|s| others & (1 << s) != 0)
            .all(|s| crate::exec::each::left(g, s))
}
