//! The condition a triggered ability compiled from card text tests when
//! its event occurs (08 "Observe"; CR 603.4 intervening "if", 603.2 a
//! trigger event's own condition): [`holds`], one evaluator for every
//! reader of a [`Cond`] (`program::subject_ok`, and an "enters tapped
//! unless" test).
//!
//! A [`cond::COUNT`] counts the objects in any zone passing the row's
//! filter (its zone literal names the battlefield for "you control N or
//! more X") on their `chars` entries, phased-out permanents excepted (CR
//! 702.26b), and compares the count with the row's value. A
//! [`cond::SOURCE`] tests the source's own entry, a [`cond::OPPONENTS`]
//! counts the controller's opponents still in the game, the three of
//! [`compare`] set the controller against the other seats, and a
//! [`cond::CHOSEN_WORD`] reads the source's word mark (CR 607.2m, 614.12b), and a
//! [`cond::MONARCH`] the controller's monarch designation bit (CR 726.2). A
//! [`cond::TURN_HISTORY`] reads a this-turn tally (`crate::exec::tally::read`,
//! CR 500.4) and a [`cond::ACTIVE`] whose turn it is (CR 102.1).
//! The filter reads the
//! context's controller and source (`FilterCx`), so "you control" and
//! "another" are the ability's.
//!
//! Cost: nothing for [`cond::NONE`] (the caller tests the kind first). A
//! count reads every slot once and tests the filter on those in use; a
//! source test one entry. `chars` must be pulled by the caller, as the
//! observe step does before it tests a subject.

mod arms;
mod caused;
mod view;

pub(crate) use arms::source_cast_x;
pub(crate) use view::{caused_view, holds_view, holds_view_for, number_view};
pub(crate) mod compare;
mod counter_nth;
mod damage;
pub(crate) mod distinct;
mod nth;
mod some_player;
mod targets;
pub(super) mod tested;
mod turn_count;

use crate::control::combat::require::ring_bearer_cond;
use gx_prog::filter::{self as pf, FilterCx, cmp};
use gx_prog::spell::{Cond, cond};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::zone_bit;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source};

/// Whether seat `s` declared an attacker this turn (CR 508.1): its mask in
/// the combat header's `attacked_seats`, which a creature put onto the
/// battlefield attacking never sets (CR 508.4) and `TurnBegin` clears. Read
/// by [`cond::ATTACKED_THIS_TURN`] and a `GET` of
/// `prop::ATTACKED_THIS_TURN`. Engine point: any seat's attack counts.
pub(crate) fn attacked_this_turn<G: EmitStore + ?Sized>(g: &mut G, s: u8) -> bool {
    let at = gx_state::event::emit::combat_at::ATTACKED_SEATS;
    let header = &*g.regions().combat;
    if gx_state::mutant::on("attacked-this-turn-any-seat") {
        let n = header.len().saturating_sub(at);
        return (0..n).any(|k| header.get(at + k).is_some_and(|&m| m != 0));
    }
    // Engine point (CR 508.1): wrong, it holds when `s` was attacked.
    if gx_state::mutant::on("attacked-this-turn-reads-defender") {
        let n = header.len().saturating_sub(at);
        return (0..n).any(|k| header.get(at + k).is_some_and(|&m| m >> s & 1 != 0));
    }
    header.get(at + usize::from(s)).is_some_and(|&m| m != 0)
}

/// Engine point (CR 508.1m): wrong, a condition tested as attackers are
/// declared counts the attacking creatures only, so a slot of status `st` that is
/// not attacking is skipped while the plan's `cursor` is the declare attackers
/// step.
#[inline(always)]
fn wrong_non_attacker(cursor: u8, st: u16) -> bool {
    gx_state::mutant::on("attack-cond-counts-attackers-only")
        && cursor == crate::control::step::id::ATTACKERS
        && st & status::ATTACKING == 0
}

/// Whether `n cmp value` holds (a `gx_prog::filter::cmp` code).
pub(crate) fn compare(n: i32, c: u8, value: i16) -> bool {
    let v = i32::from(value);
    match c {
        cmp::EQ => n == v,
        cmp::NE => n != v,
        cmp::LT => n < v,
        cmp::LE => n <= v,
        cmp::GT => n > v,
        cmp::GE => n >= v,
        _ => false,
    }
}

/// Whether `n cmp m` holds for two counts.
pub(super) fn compare_counts(n: i32, c: u8, m: i32) -> bool {
    match c {
        cmp::EQ => n == m,
        cmp::NE => n != m,
        cmp::LT => n < m,
        cmp::LE => n <= m,
        cmp::GT => n > m,
        cmp::GE => n >= m,
        _ => false,
    }
}

/// Whether [`cond::COUNT_VS_EVENT`] holds (CR 603.4, 603.2): the one filter
/// counted with the event's seat as "you" against the same with the
/// controller (`cx`'s). Engine point: the event's seat is the controller.
fn count_vs_event<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
    ev: Option<&Event>,
) -> bool {
    let Some(s) = event_seat(g, v, ev) else {
        return false;
    };
    count_vs_seat(
        g,
        v,
        prog,
        c,
        cx,
        s,
        gx_state::mutant::on("count-vs-reads-controller"),
    )
}

/// Whether [`cond::COUNT_VS_DEFENDING`] holds (CR 506.2, 603.4): the seat the
/// source attacks, read live (none when the source is not an attacker, so the
/// test fails), as [`count_vs_event`] reads the event's. Engine point: the
/// defending seat is counted as the controller.
fn count_vs_defending<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
) -> bool {
    let s = crate::control::combat::defended::defending_of_source(g, cx.source);
    s != gx_prog::filter::NO_DEFENDING
        && count_vs_seat(
            g,
            v,
            prog,
            c,
            cx,
            s,
            gx_state::mutant::on("count-vs-defending-reads-controller"),
        )
}

/// The filter counted with `seat` as "you" against the same with the
/// controller (`cx`'s), compared by the row's `cmp`; `wrong` (an engine point) counts
/// the controller twice.
fn count_vs_seat<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
    seat: u8,
    wrong: bool,
) -> bool {
    let seat = if wrong { cx.controller } else { seat };
    let by = compare::Measure::Count(&c.filter);
    compare::seat_against(g, (v, prog), by, cx, (seat, cx.controller), (c.cmp, 0))
}

/// Whether [`cond::COUNT_VS_COUNTERS`] holds (CR 603.4, 122.1): the objects
/// passing the filter against the counters of kind `value` on the source, read
/// live. Engine point: the source is read as holding none.
fn count_vs_counters<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
) -> bool {
    let n = tally(g, v, prog, &c.filter, cx, None);
    let r = g.regions();
    let held = gx_state::store::resolve(r.slots, ObjRef::from_u32(cx.source))
        .and_then(|si| r.slots.get(usize::from(si)))
        .map_or(0, |s| {
            gx_view::sba_cand::counter::counters_in(r.counter_spill, s, c.value as u8)
        });
    let held = if gx_state::mutant::on("count-vs-counters-reads-none") {
        0
    } else {
        i32::try_from(held).unwrap_or(i32::MAX)
    };
    compare_counts(n, c.cmp, held)
}

/// Whether the gift was promised for the source (CR 702.174b, 603.4): a fact
/// of the source, live or kept when it departed (D-ARCH1).
fn gift_promised<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> bool {
    gx_state::facts::get(crate::facts::of(g, None, source), gx_state::facts::GIFT) != 0
}

/// Whether the permanent of `e` is being declared as an attacker, or isn't, as `c` asks (CR 508.1f).
fn being_declared<G: EmitStore + ?Sized>(g: &mut G, e: &Event, c: &Cond) -> bool {
    crate::control::combat::declared::now(g, e.a) == (c.value != 0)
}

/// Whether the source's spell was cast for the alternative cost `cost` (CR 118.9,
/// 702.74a): the facts word's `ALT`, designated as the spell was cast and
/// carried to the permanent. Engine point: the test always holds.
fn alt_paid<G: EmitStore + ?Sized>(g: &mut G, source: u32, cost: i16) -> bool {
    gx_state::mutant::on("alt-paid-cond-ignored")
        || gx_state::facts::cast_for(crate::facts::of(g, None, source), cost as u64)
}

/// Whether the source's spell was cast, from the zone `want` names (the zone
/// code + 1, 0 for any; CR 601.2a, 603.4): the facts word's `ZONE`, designated
/// as the spell was cast and carried to the permanent; 0 for a copy or an
/// object put onto the battlefield (CR 707.10, 400.7). A hand is `ctl`'s own. Engine point: the test
/// holds for an object that was put there too.
fn cast_from<G: EmitStore + ?Sized>(g: &mut G, (source, ctl): (u32, u8), want: i16) -> bool {
    let by_you = want & cond::CAST_FROM_BY_YOU != 0;
    let want = want & !cond::CAST_FROM_BY_YOU;
    if gx_state::mutant::on("cast-test-true-when-put") {
        return true;
    }
    if by_you
        && gx_state::facts::get(
            crate::facts::of(g, None, source),
            gx_state::facts::CAST_BY_OTHER,
        ) != 0
    {
        return false;
    }
    let z = crate::facts::cast_from(g, None, source, ctl);
    if want == 0 { z != 0 } else { z == want as u64 }
}

/// Whether the object `ev` moves had a counter as it last existed (CR 603.10a,
/// 122.1): a look-back event is matched before its batch is written, so the
/// slot still holds the cells (an inline one or the spill chain).
fn had_counters<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    if ev.event_kind() != Some(K::ZoneMove) {
        return false;
    }
    let r = g.regions();
    gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| {
            s.stack_source == 0
                && (s.counters_0 | s.counters_1 | s.counters_2 != 0 || s.spill != zone::END)
        })
}

/// Whether the number of counters of one kind on the object `ev` moves, as it
/// last existed, compares as `c` says (`cond::SUBJECT_COUNTERS`: the kind in
/// `value`'s high byte, the threshold in its low byte; CR 603.10a, 122.1):
/// read like [`had_counters`], before the move is written. An event that is
/// not a move counts none.
fn subject_counters<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, c: &Cond) -> bool {
    let n = if ev.event_kind() == Some(K::ZoneMove) {
        subject_count(g, ev, (c.value >> 8) as u8)
    } else {
        0
    };
    compare(n, c.cmp, c.value & 0xff)
}

/// The count of counter kind `id` on the slot `ev` (a `ZoneMove`) moves.
fn subject_count<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, id: u8) -> i32 {
    let r = g.regions();
    let n = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))
        .and_then(|si| r.slots.get(usize::from(si)))
        .map_or(0, |s| {
            gx_view::sba_cand::counter::counters_in(r.counter_spill, s, id)
        });
    // Engine point: the count is always read as none.
    if gx_state::mutant::on("subject-counters-read-none") {
        return 0;
    }
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// The bit of designation `id` in a seat's designations. Engine point: every one is the monarch's.
pub(crate) fn designation_bit(id: u8) -> u8 {
    if gx_state::mutant::on("designation-read-as-monarch") {
        return 1 << gx_state::event::designation::MONARCH;
    }
    1 << (id & 7)
}

/// CR 603.4, 726.2, 727.2: whether the monarch, or who has the designation `c`
/// names, is one of the players `c` names: the controller `ctl`, some player, or
/// some opponent of `ctl`; negated by `cmp` ("if there is no monarch"). Engine points: the test always holds, and the
/// controller alone is asked.
pub(super) fn monarch_row<G: EmitStore + ?Sized>(g: &mut G, c: &Cond, ctl: u8) -> bool {
    use gx_prog::spell::cond::monarch;
    let [who, id] = c.value.to_le_bytes();
    let who = i16::from(who);
    let bit = designation_bit(id);
    let mine = usize::from(ctl);
    let alone = who == monarch::YOU || gx_state::mutant::on("monarch-trigger-cond-reads-you");
    let mut seats = g.regions().seats.iter().enumerate();
    let is = seats.any(|(s, x)| {
        let asked = if alone {
            s == mine
        } else {
            who == monarch::ANY || s != mine
        };
        asked && x.designations & bit != 0
    });
    gx_state::mutant::on("monarch-trigger-cond-ignored") || is != (c.cmp != 0)
}

/// CR 702.131c, 702.131d, 603.4: whether seat `ctl` has the city's blessing.
/// Engine points: any seat's blessing counts, or everybody has it.
pub(crate) fn blessed_row<G: EmitStore + ?Sized>(g: &mut G, ctl: u8) -> bool {
    let bit = 1u8 << gx_state::event::designation::CITYS_BLESSING;
    let rows = g.regions().seats;
    gx_state::mutant::on("blessing-read-always")
        || (gx_state::mutant::on("blessing-read-any-seat")
            && rows.iter().any(|s| s.designations & bit != 0))
        || rows
            .get(usize::from(ctl))
            .is_some_and(|s| s.designations & bit != 0)
}

/// CR 702.195b, 608.2h: whether seat `ctl` has an enduring story.
pub(crate) fn story_row<G: EmitStore + ?Sized>(g: &mut G, ctl: u8) -> bool {
    designated_row(g, ctl, gx_state::event::designation::ENDURING_STORY)
}

/// Whether seat `ctl` has designation `id` (CR 702.195b).
pub(crate) fn designated_row<G: EmitStore + ?Sized>(g: &mut G, ctl: u8, id: u8) -> bool {
    gx_view::ce::seat_has(g.regions().seats, ctl, id.into())
}

/// CR 702.112a, 603.4: the source's renowned designation against the row.
/// Engine point: the designation reads as unset.
pub(super) fn renowned_row<G: EmitStore + ?Sized>(g: &mut G, source: u32, c: &Cond) -> bool {
    let w = crate::facts::of(g, None, source);
    let on = gx_state::facts::get(w, gx_state::facts::RENOWNED) != 0;
    compare(
        i32::from(on && !gx_state::mutant::on("renown-cond-ignored")),
        c.cmp,
        c.value,
    )
}

/// CR 603.4: the kick test of a row, negated by a non-zero `cmp` ("if it
/// wasn't kicked"). Engine point: the negation is dropped.
fn kicked_row<G: EmitStore + ?Sized>(g: &mut G, source: u32, c: &Cond) -> bool {
    let not = c.cmp != 0 && !gx_state::mutant::on("not-kicked-tests-kicked");
    kicked(g, source, c.value) != not
}

/// Whether the source's spell was kicked, or kicked with a named kicker cost
/// (CR 702.33d-f): `value` is a kick mask, 0 for any kick (point: any, 702.33f).
fn kicked<G: EmitStore + ?Sized>(g: &mut G, source: u32, value: i16) -> bool {
    let r = g.regions();
    gx_state::store::resolve(r.slots, ObjRef::from_u32(source))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| {
            let k = crate::act::lki::slot_kicks(s);
            match value {
                m if m != 0 && !gx_state::mutant::on("kicked-with-any-kick") => k & (m as u16) != 0,
                _ => gx_prog::casting::kick::total(k) > 0,
            }
        })
}

/// The objects in any zone passing `f` (phased-out permanents excepted, CR
/// 702.26b), read on their `chars` entries: their number, or with `size`
/// their total power (`true`: toughness), each as it is (a noncreature has none, CR 208.1,
/// 208.3; "creatures you control have total power 8 or greater").
pub(super) fn tally<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    f: &pf::Filter,
    cx: &FilterCx,
    size: Option<bool>,
) -> i32 {
    let mut n = 0i32;
    each_passing(g, v, prog, f, cx, |si, _| {
        n += match size {
            None => 1,
            Some(true) => i32::from(chars::toughness(v, si).unwrap_or(0)),
            Some(false) => i32::from(chars::power(v, si).unwrap_or(0)),
        };
    });
    n
}

/// The counters of a permanent that a count tests (CR 122.1). Engine point: wrong, none is seen.
#[inline(always)]
fn fill_counted(
    c: &mut pf::Candidate,
    f: &pf::Filter,
    spill: &[gx_state::store::d01_store_identity_zones::CounterCell],
    s: &gx_state::store::d01_store_identity_zones::Slot,
) {
    if !gx_state::mutant::on("counted-counters-unread") {
        chars::fill_counters(c, f, spill, Some(s));
    }
}

/// Calls `on` with the slot and the entry of each object [`tally`] counts, in slot order.
#[inline(always)]
pub(crate) fn each_passing<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    f: &pf::Filter,
    cx: &FilterCx,
    mut on: impl FnMut(usize, &gx_state::store::d06_layers::ChEntry),
) {
    // CR 701.42b: a name test reads the source's meld partner through the program.
    let fixed;
    let cx = if f.reads_meld_partner() || f.reads_source_name() {
        fixed = FilterCx {
            meld_name: crate::filter_cx::meld_name(g, v, prog, f, cx.source),
            source_name: crate::filter_cx::source_name(g, v, prog, f, cx.source, 0),
            ..*cx
        };
        &fixed
    } else {
        cx
    };
    let r = g.regions();
    // Wrong rule the scenario crate turns on (docs/hld/16-scenarios.md): a count of
    // permanents also takes cards of other zones, as if they stood on the board.
    let off_board = gx_state::mutant::on("permanent-scan-takes-other-zones");
    let named = f.only_zone(zone_bit::BATTLEFIELD) && !off_board;
    for (si, s) in r.slots.iter().enumerate() {
        // CR 108.2: a copy of a card that waits to be cast is no card of its zone.
        if s.zone == zone::NONE || s.status & status::PHASED_OUT != 0 || zone::no_card(s, r.n) {
            continue;
        }
        if wrong_non_attacker(r.turn_plan.cursor, s.status) {
            continue;
        }
        let Some(e) = chars::get_named(v, named, si) else {
            continue;
        };
        let e = if off_board {
            chars::as_on_battlefield(e)
        } else {
            e
        };
        let o = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        let mut c = chars::candidate(prog, &e, o, f, Some(s));
        crate::facts::fill_turn_history(&mut c, f, &r, si);
        crate::facts::fill_damage_pair(&mut c, f, &r, cx, o);
        // CR 700.9, 122.1: "modified" reads the object's counters and attachments.
        if f.reads_counters() {
            let st = (&*r.slots, &*r.counter_spill);
            fill_counted(&mut c, f, r.counter_spill, s);
            chars::fill_worn(&mut c, f, (v, prog), st, (si, cx.controller));
        }
        // CR 208.4b, 702.51a: a base size, or what its face or an effect gives it.
        if f.reads_printed() {
            chars::fill_face(&mut c, f, ((v.chars_spill, &*r.patches), prog), Some(s), &e);
        }
        if f.reads_defender() && f.reads_combat_defender() {
            c.defender = crate::control::combat::defender_code(&r, v, si, cx.controller, f);
            c.blocked_by = crate::control::combat::blocked_by_bits(&r, f, o, cx, 0);
        }
        if pf::test(f, &c, cx) {
            on(si, &e);
        }
    }
}

/// The number of `ctl`'s opponents still in the game: every other seat whose
/// bit the header's left-the-game mask does not hold (CR 102.2, 102.3,
/// 800.4a).
pub(super) fn opponents<G: EmitStore + ?Sized>(g: &mut G, ctl: u8) -> i32 {
    let n = crate::exec::seats(g).min(8) as u8;
    (0..n)
        .filter(|&s| s != ctl && !crate::exec::each::left(g, s))
        .count() as i32
}

/// The seat the event names ("that player"; a step names the active seat; an
/// object event names its subject's controller, CR 603.2, 603.10a), `None`
/// with no event or when the object has no `chars` entry.
fn event_seat<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    ev: Option<&Event>,
) -> Option<u8> {
    let e = ev?;
    if e.event_kind() == Some(K::ZoneMove) && e.cause == zone::Cause::Create as u8 {
        return Some(crate::act::entering::create_owner(e));
    }
    // The seat of a `Tap` is who tapped it, and "that player" its controller (CR 701.26a).
    if e.seat() != gx_state::event::SEAT_NONE && e.event_kind() != Some(K::Tap) {
        return Some(e.seat());
    }
    match e.event_kind() {
        Some(gx_state::event::EventKind::StepBegin) => Some(g.regions().turn_plan.active),
        Some(gx_state::event::EventKind::DamageDealt) if e.b < crate::exec::SEAT_LIMIT => {
            u8::try_from(e.b).ok()
        }
        _ => {
            let obj = super::event_object(e);
            if obj == 0 {
                return None;
            }
            chars::controller_at(v, usize::from(ObjRef::from_u32(obj).slot))
        }
    }
}

/// Whether the turn plan cursor is in the combat phase (CR 506.1).
pub(super) fn during_combat<G: EmitStore + ?Sized>(g: &mut G) -> bool {
    (crate::control::step::id::BEGIN_COMBAT..=crate::control::step::id::END_COMBAT)
        .contains(&g.regions().turn_plan.cursor)
}

/// Whether [`cond::STEP`] holds (CR 500.1): the turn is in the row's step or, with
/// [`cond::IN_WINDOW`], `ctl` is in its timing window (CR 102.1, 506.1).
pub(super) fn step_row<G: EmitStore + ?Sized>(g: &mut G, c: &Cond, ctl: u8) -> bool {
    if c.value & cond::IN_WINDOW != 0 {
        // Engine point (wrong): the part of the turn is not tested.
        if gx_state::mutant::on("trigger-window-ignored") {
            return true;
        }
        return crate::control::cast::turn_bound::combat_window_ok(g, ctl, c.value as u8);
    }
    i16::from(g.regions().turn_plan.cursor) == c.value
}

/// Whether [`cond::FIRST_TURNS`] holds (CR 500.1, 102.1): the turns `ctl` has begun, an extra one
/// too (CR 500.7) and a skipped one not (CR 614.10), and only while the turn is theirs.
fn first_turns<G: EmitStore + ?Sized>(g: &mut G, c: &Cond, ctl: u8) -> bool {
    let r = g.regions();
    // Engine point (CR 102.1): another player's turn counts by the turns `ctl` has begun.
    let theirs = r.turn_plan.active == ctl || gx_state::mutant::on("first-turns-on-any-turn");
    let begun = r
        .seat_facts
        .get(usize::from(ctl))
        .map_or(0, |f| f.turns_taken);
    // Engine point: the last of them is left out.
    let last = c.value - i16::from(gx_state::mutant::on("first-turns-end-early"));
    (theirs && i32::from(begun) <= i32::from(last)) == (c.cmp != cmp::NE)
}

/// Whether [`cond::ACTIVE`] holds (CR 102.1, 603.4): `value` bit 0 is
/// "is / is not"; bit 1 set compares the event's seat ("that player",
/// CR 603.2) instead of the controller. Engine point: the test always holds.
fn active_holds<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    c: &Cond,
    ctl: u8,
    ev: Option<&Event>,
) -> bool {
    gx_state::mutant::on("active-cond-ignored") || {
        let seat = if c.value & 2 != 0 {
            event_seat(g, v, ev)
        } else {
            Some(ctl)
        };
        seat.is_some_and(|s| (g.regions().turn_plan.active == s) == (c.value & 1 != 0))
    }
}

/// CR 702.179e, 603.4: `value` 0=controller, 1=event seat, 2=active; `cmp != 0` negates.
pub(super) fn max_speed_holds<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    c: &Cond,
    ctl: u8,
    ev: Option<&Event>,
) -> bool {
    let seat = match c.value {
        1 => event_seat(g, v, ev),
        2 => Some(g.regions().turn_plan.active),
        _ => Some(ctl),
    };
    seat.is_some_and(|s| {
        let r = g.regions();
        r.seats.get(usize::from(s)).is_some_and(|x| x.speed >= 4) != (c.cmp != 0)
    })
}

/// Whether a life condition holds (CR 119.1, 603.4): the controller's life
/// total for [`cond::LIFE`], or for [`cond::EVENT_LIFE`] that of the seat the
/// event names ("that player"; a step names the active seat), compared with
/// the row's number. No event, no seat: it does not hold.
pub(super) fn life<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    c: &Cond,
    ctl: u8,
    ev: Option<&Event>,
) -> bool {
    let seat = match c.kind {
        cond::LIFE | cond::LIFE_OVER_START => ctl,
        _ => match event_seat(g, v, ev) {
            Some(s) => s,
            None => return false,
        },
    };
    let r = g.regions();
    let start = match c.kind {
        cond::LIFE_OVER_START => {
            gx_view::derive::start_life(r.seat_facts, usize::from(seat)).unwrap_or(0)
        }
        _ => 0,
    };
    r.seats
        .get(usize::from(seat))
        .is_some_and(|s| compare(s.life - start, c.cmp, c.value))
}

/// Whether the object `source` chose the word `value` as it entered
/// (CR 607.2f, 607.2m): its own mark, one index per word of its face's choice.
/// A source whose slot now holds another object reads no word (CR 400.7), and
/// a look-back event is matched before the batch is written, so the mark is
/// still there (CR 603.10a).
pub(super) fn chosen_word<G: EmitStore + ?Sized>(g: &mut G, source: u32, value: i16) -> bool {
    // Engine point (CR 607.2m): wrong, the abilities of every word function.
    if gx_state::mutant::on("anchor-ignored") {
        return true;
    }
    let si = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(source));
    // Engine point: a token copy's anchored ability reads no anchor, so it
    // functions whatever word the copy chose.
    if gx_state::mutant::on("copy-anchored-ability-unlinked")
        && si.is_some_and(|si| {
            g.regions()
                .slots
                .get(usize::from(si))
                .is_some_and(|s| s.status & status::TOKEN != 0)
        })
    {
        return true;
    }
    // CR 607.5a: no word was chosen for the abilities a copy effect gave it.
    si.filter(|&si| !crate::chosen::unlinked(g, usize::from(si)))
        .and_then(|si| crate::chosen::chosen_word(g, usize::from(si)))
        .is_some_and(|w| i16::from(w) == value)
}

/// Whether the other object of `e`'s pair passes `c`'s filter (CR 603.2): the blocker (`a`,
/// value 1, for a "becomes blocked by" row) or the attacker (`b`, value 0) of a
/// block (CR 509.3a, 509.3d), the source of damage for a row about its recipient or the
/// recipient for a row about its source, the creature sacrificed to an exploit (`b`, read before the batch; CR 702.110b).
fn pair_other<G: EmitStore + ?Sized>(
    (g, v, prog): (&mut G, &gx_view::derive::View<'_>, &dyn Program),
    (c, cx): (&Cond, &FilterCx),
    e: Option<&Event>,
) -> bool {
    let Some(e) = e else { return false };
    let f = &c.filter;
    // Engine points (CR 509.3a, 702.110b, 603.2): the test is skipped; or it reads
    // the row's own creature.
    if c.kind == cond::EXPLOITED_OTHER {
        let own = gx_state::mutant::on("exploited-other-reads-own");
        return gx_state::mutant::on("exploited-other-ignored")
            || obj_matches((g, v, prog), (if own { e.a } else { e.b }, f, cx), false);
    }
    if !(0..=1).contains(&c.value) {
        return super::dmgtrig::other_ok((g, v, prog), (f, cx), e, c.value);
    }
    let own = gx_state::mutant::on("block-pair-other-reads-own");
    let other = if (c.value == 1) != own { e.a } else { e.b };
    e.event_kind() == Some(K::DeclareBlocker)
        && (gx_state::mutant::on("block-pair-other-ignored")
            || obj_matches((g, v, prog), (other, f, cx), false))
}

/// Whether live object `obj` matches `f` under `cx` (with counters if requested).
pub(super) fn obj_matches<G: EmitStore + ?Sized>(
    (g, v, prog): (&mut G, &gx_view::derive::View<'_>, &dyn Program),
    (obj, f, cx): (u32, &pf::Filter, &FilterCx),
    counters: bool,
) -> bool {
    let r = g.regions();
    gx_state::store::resolve(r.slots, ObjRef::from_u32(obj)).is_some_and(|si| {
        let si = usize::from(si);
        chars::get(v, si).is_some_and(|e| {
            let slot = r.slots.get(si);
            let mut k = chars::candidate(prog, &e, obj, f, slot);
            crate::facts::fill_turn_history(&mut k, f, &r, si);
            crate::facts::fill_damage_pair(&mut k, f, &r, cx, obj);
            if counters {
                chars::fill_counters(&mut k, f, r.counter_spill, slot);
            }
            let st = (&*r.slots, &*r.counter_spill);
            chars::fill_worn(&mut k, f, (v, prog), st, (si, cx.controller));
            pf::test(f, &k, cx)
        })
    })
}

/// Whether `c`'s count holds with the seat of event `ev` as the filter's "you" (CR 603.4).
fn event_count<G: EmitStore + ?Sized>(
    (g, v, prog): (&mut G, &gx_view::derive::View<'_>, &dyn Program),
    c: &Cond,
    mut cx: FilterCx,
    ev: Option<&Event>,
) -> bool {
    event_seat(g, v, ev).is_some_and(|s| {
        cx.controller = s;
        compare(tally(g, v, prog, &c.filter, &cx, None), c.cmp, c.value)
    })
}

/// Whether the size of `ctl`'s party (CR 700.8a) or its devotion to the row's colours (CR 700.5)
/// compares as `c` says: each by the reader a cost and a static use.
#[cold]
#[inline(never)]
fn own_total<G: Source + ?Sized>(
    g: &G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    c: &Cond,
    ctl: u8,
) -> bool {
    // Engine point (CR 603.4): the number is not asked for.
    if gx_state::mutant::on("own-total-condition-ignored") {
        return true;
    }
    let f = g.facts();
    let [n, colours] = c.value.to_le_bytes();
    let have = if c.kind == cond::PARTY_SIZE {
        i32::from(chars::party::size(prog, &f, v, ctl))
    } else {
        chars::devotion::of_seat(prog, &f, v, ctl, colours) as i32
    };
    compare(have, c.cmp, i16::from(n))
}

/// What filter `f` reads beside the object, for an ability controlled by `ctl` whose source
/// is `source`, as event `ev` is seen (CR 603.4).
#[inline(always)]
fn context<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    f: &pf::Filter,
    (ctl, source): (u8, u32),
    ev: Option<&Event>,
) -> FilterCx {
    let mut cx = FilterCx {
        controller: ctl,
        source,
        attached: if f.reads_attached() {
            super::attached_of(g.regions().slots, source)
        } else {
            0
        },
        source_card: 0,
        protector: crate::chosen::protector_cx(g, f, source),
        // CR 510.2: the seats the source dealt combat damage to, for an atom that asks.
        mark: crate::target::mark_of(g, f, source),
        origin: crate::filter_cx::asked_by(g, f, (0, source)),
        ..FilterCx::default()
    };
    // CR 607.2: the source's own choice, for an atom that asks for it.
    if f.reads_chosen() {
        crate::chosen::fill_cx(g, &mut cx);
    }
    // CR 506.2, 508.5: the player the source attacks, or the event's attacker, for an atom that asks.
    if f.reads_defending() {
        let of = match ev {
            // Wrong engine (scenario mutant, CR 508.5): whom the source attacks, not the event's attacker.
            Some(e)
                if f.reads_event_defending()
                    && !gx_state::mutant::on("event-defender-is-the-sources") =>
            {
                super::event_object(e)
            }
            _ => source,
        };
        cx.defending = crate::control::combat::defended::defending_of_source(g, of);
    }
    super::operand::fill(g, v, f, &mut cx); // CR 603.4: the source's own power or toughness
    arms::fill_event(g, v, ev, (f, &mut cx));
    cx
}

/// Gives `each` the objects the spell cast by `ev` targets that pass the target test `c`
/// ([`cond::SPELL_TARGETS`]) of an ability of `source`, in the order of the spell's targets; an object
/// that is a target twice comes twice.
#[cold]
#[inline(never)]
pub(super) fn spell_targets<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    c: &Cond,
    (ctl, source): (u8, u32),
    ev: &Event,
    mut each: impl FnMut(u32),
) {
    let v = d.view();
    let cx = context(g, &v, &c.filter, (ctl, source), Some(ev));
    let only = c.value & cond::ONLY_TARGET != 0;
    targets::any(g, &v, prog, (&c.filter, &cx), ev, (only, false), |t| {
        each(t);
        false
    });
}

/// The most spells one player cast in the turn before, against the row's number (CR 603.4, 601.2i).
fn spells_last_turn_max<G: EmitStore + ?Sized>(g: &mut G, c: &Cond) -> bool {
    let most = i32::from(g.regions().header.spells_prev_max);
    compare(most, c.cmp, c.value)
}

/// Whether condition `c` holds now for an ability controlled by `ctl`
/// whose source is the object `source` (an ObjRef): [`cond::NONE`] always,
/// a count or source test as the module says, an unknown kind never. `seen` is
/// the event that raised the trigger with the events of its batch after it,
/// `None` where a condition is tested with no event (an enters condition): a [`cond::TALLY_NTH`] on a life gain reads
/// that gain's amount, less the gains of its seat that `later` events of the
/// same batch folded after it.
pub(crate) fn holds<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    c: &Cond,
    ctl: u8,
    source: u32,
    seen: Option<(&Event, &[Event])>,
) -> bool {
    let ev = seen.map(|(e, _)| e);
    let v = d.view();
    let cx = context(g, &v, &c.filter, (ctl, source), ev);
    match c.kind {
        cond::NONE => true,
        cond::COUNT => compare(tally(g, &v, prog, &c.filter, &cx, None), c.cmp, c.value),
        cond::SOURCE => obj_matches((g, &v, prog), (source, &c.filter, &cx), true),
        cond::ATTACHED => {
            let host = super::attached_of(g.regions().slots, source);
            host != 0 && obj_matches((g, &v, prog), (host, &c.filter, &cx), false)
        }
        cond::SUM_POWER_AT_LEAST | cond::SUM_TOUGHNESS => {
            let size = Some(c.kind == cond::SUM_TOUGHNESS);
            compare(tally(g, &v, prog, &c.filter, &cx, size), c.cmp, c.value)
        }
        cond::LIFE | cond::EVENT_LIFE | cond::LIFE_OVER_START => life(g, &v, c, ctl, ev),
        cond::EVENT_DAMAGE | cond::EVENT_DAMAGE_TO | cond::EVENT_DAMAGE_BY => {
            seen.is_some_and(|(e, later)| damage::holds(c, e, later))
        }
        cond::COUNTER_NTH => seen.is_some_and(|(e, later)| counter_nth::holds(g, c, e, later)),
        cond::OPP_POISON => some_player::opponent_poison(g, c, ctl),
        cond::LOWEST_LIFE => some_player::lowest_life(g, c),
        cond::SPELLS_LAST_TURN_MAX => spells_last_turn_max(g, c),
        // CR 603.4: "that player" is the filter's "you".
        cond::EVENT_COUNT => event_count((g, &v, prog), c, cx, ev),
        // CR 603.4, 603.2: "that player" against the controller, the one
        // filter read with each as "you". Engine point: the event's seat is
        // counted as the controller.
        cond::COUNT_VS_EVENT => count_vs_event(g, &v, prog, c, &cx, ev),
        // CR 506.2, 603.4: the defending player against the controller.
        cond::COUNT_VS_DEFENDING => count_vs_defending(g, &v, prog, c, &cx),
        // CR 603.4, 122.1: a count against the source's counters of one kind.
        cond::COUNT_VS_COUNTERS => count_vs_counters(g, &v, prog, c, &cx),
        cond::RING_BEARER => ring_bearer_cond(g, &v, prog, (source, ctl), c.value != 0),
        // CR 607.2m, 614.12b: an ability anchored to a word functions only
        // while its object's word choice is that word (CR 607.2f). The mark
        // names the object (CR 400.7), so a source whose slot now holds
        // another object reads no word and the condition fails. The test runs
        // when the event occurs, never again as the ability resolves (CR 603.4
        // does not apply): an anchored trigger still resolves from a source
        // that has left the battlefield, and a look-back event is matched
        // before the batch is written, while the mark is still there.
        cond::CHOSEN_WORD => chosen_word(g, source, c.value),
        // CR 509.3e: the declared blocker count (`arms::event_n_holds`).
        cond::EVENT_N => ev.is_some_and(|e| arms::event_n_holds(c, e)),
        cond::GIFT_PROMISED => gift_promised(g, source),
        cond::MANA_SPENT => arms::mana_spent_holds(g, d, c, source, ev),
        // CR 107.3m, 603.4: "if X is 5 or more" on the source's own enters trigger.
        cond::CAST_X => compare(arms::source_cast_x(g, source), c.cmp, c.value),
        // CR 702.74a, 603.4: "if its evoke cost was paid".
        cond::ALT_PAID => alt_paid(g, source, c.value),
        // CR 601.2a, 603.4: "if you cast it (from your hand)".
        cond::CAST_FROM => cast_from(g, (source, ctl), c.value) != (c.cmp == cmp::NE),
        // CR 601.2a, 603.2, 108.3: the cast zone `CastCommitted` carries,
        // optional caster-ownership test, and optional negation.
        cond::EVENT_CAST_FROM => ev.is_some_and(|e| arms::event_cast_from(g, e, c, ctl)),
        // CR 509.3a, 509.3d, 702.110b, 603.2: the object of the pair the row's own
        // filter does not read.
        cond::BLOCK_PAIR_OTHER | cond::EXPLOITED_OTHER => pair_other((g, &v, prog), (c, &cx), ev),
        cond::PARTY_SIZE | cond::DEVOTION => own_total(g, &v, prog, c, ctl),
        cond::SUBJECT_HAD_COUNTERS => ev.is_some_and(|e| had_counters(g, e)),
        // CR 603.10a, 603.4: "if it had no +1/+1 counters on it".
        cond::SUBJECT_COUNTERS => ev.is_some_and(|e| subject_counters(g, e, c)),
        cond::KICKED => kicked_row(g, source, c),
        // CR 702.112a, 603.4: the source's own designation when the event occurs.
        cond::RENOWNED => renowned_row(g, source, c),
        // CR 508.1f, 603.4: "if it isn't being declared as an attacker".
        cond::DECLARED_ATTACKER => ev.is_some_and(|e| being_declared(g, e, c)),
        cond::TRIBUTE_UNPAID => crate::chosen::tribute_unpaid(g, source), // CR 702.104b
        cond::ECHO => crate::act::echo::due(g, source, ctl),
        cond::OPPONENTS => compare(opponents(g, ctl), c.cmp, c.value),
        // CR 603.2: "the Nth time this turn", counted after the event's own fold. A
        // draw is one card (121.2), so the tally is the count; life gained is the
        // event's points (119.9), so a first gain (n = 1) holds when nothing was
        // gained before it, i.e. when the tally is this gain's own amount.
        cond::TALLY_NTH => nth::tally_nth(g, &v, prog, ctl, c, seen),
        // CR 603.2: per-object this-turn count under the link id in the filter slot.
        cond::OBJ_TURN_NTH => turn_count::obj_turn_nth(g, c, seen),
        // CR 500.1, 603.4: the turn plan's cursor names the step now, which
        // is the step the event occurred in (an event is tested as it occurs).
        cond::STEP => step_row(g, c, ctl),
        cond::FIRST_TURNS => first_turns(g, c, ctl),
        cond::LATER_DRAW => seen.is_some_and(|s| nth::later_draw(g, c, s)),
        cond::DURING_COMBAT => during_combat(g),
        // CR 603.4, 726.2: "if you're the monarch", the controller's own
        // designation bit when the event occurs (`prop::MONARCH` reads the
        // same bit on resolution). Engine point: the test always holds.
        cond::MONARCH => monarch_row(g, c, ctl),
        cond::CITYS_BLESSING => blessed_row(g, ctl),
        cond::TURN_HISTORY => some_player::row_holds(g, &v, prog, c, (ctl, source), ev),
        // CR 508.1, 508.4, 603.4: "if you attacked this turn" (value 1) or
        // "if you didn't" (value 0), when the event occurs.
        cond::ATTACKED_THIS_TURN => attacked_this_turn(g, ctl) == (c.value != 0),
        // CR 508.3b: the attackers of the player this declaration attacks.
        cond::ATTACKERS_ON_PLAYER => ev.is_some_and(|e| {
            let n = super::attack::count_on_player(g, d, prog, &c.filter, &cx, e);
            compare(n, c.cmp, c.value)
        }),
        // CR 506.5: the only attacker the declaration made.
        cond::ATTACKS_ALONE => ev.is_some_and(|e| super::attack::declared_alone(g, e)),
        // CR 603.2h: the action, not the trigger, is limited; declining uses nothing up.
        cond::ONCE_NOT_TAKEN => !crate::marks::once_taken(g, source, c.value as u8, ctl),
        // CR 508.3b: the attackers of the player, or the planeswalker's
        // controller, this declaration attacks.
        cond::ATTACKERS_ON_DEFENDER => ev.is_some_and(|e| {
            let n = super::attack::count_on_defender(g, d, prog, &c.filter, &cx, e);
            compare(n, c.cmp, c.value)
        }),
        cond::ACTIVE => active_holds(g, &v, c, ctl, ev),
        // CR 702.179e, 603.4: max speed (`speed >= 4`) on the tested seat.
        cond::MAX_SPEED => max_speed_holds(g, &v, c, ctl, ev),
        // CR 115.9b, 603.2: "a spell that targets ...", when the event occurs.
        cond::SPELL_TARGETS => {
            let only = c.value & cond::ONLY_TARGET != 0;
            // Engine point (CR 115.9b): a player it targets is not looked at.
            let player = c.value & cond::OR_A_PLAYER != 0
                && !gx_state::mutant::on("activated-aims-at-objects-alone");
            let how = (only, player);
            ev.is_some_and(|e| targets::any(g, &v, prog, (&c.filter, &cx), e, how, |_| true))
        }
        // CR 603.2, 608.2: what causes the event, as it occurs.
        cond::CRAFTING => crate::control::cause::crafting(g, prog, ctl),
        cond::CAUSED => ev.is_some_and(|e| caused::holds((g, &v, prog), c, (&cx, ctl), e)),
        k if distinct::property(k).is_some() => distinct::holds(g, &v, prog, c, &cx),
        // CR 603.4, 702.105a, 508.3a: seat comparisons and attacked-player tests; unknown kinds are false.
        _ => compare::holds(g, &v, prog, c, &cx, (ctl, ev)),
    }
}
