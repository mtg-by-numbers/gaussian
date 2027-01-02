//! `gx-core::trigger::cond::compare`: the conditions that set the controller
//! against the other seats (CR 603.4): [`cond::OPP_MORE_LIFE`] and
//! [`cond::OPP_MORE_COUNT`] ("if an opponent has more life than you", "if an
//! opponent controls more creatures than you", "if you have more cards in hand
//! than each opponent": four forms, `cond::AHEAD` to `cond::NONE_LEVEL`, and two of any player,
//! `cond::SOME_LEADS` and `cond::EVENT_LEADS`), over [`seat_against`], and [`cond::HIGHEST_OF`] ("if you control the artifact with the
//! highest mana value or tied").
//!
//! An opponent who has left the game is no opponent (CR 800.4a, 102.3). A
//! count reads each seat in turn as the filter's "you", on the objects'
//! `chars` entries, phased-out permanents excepted (CR 702.26b). The highest
//! property is read over every object passing the filter, whoever controls it.

use gx_prog::filter::{self as pf, FilterCx, cmp, prop};
use gx_prog::spell::{Cond, cond};
use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::zone_bit;
use gx_view::chars;
use gx_view::derive::{Program, View};

/// The seats of the game as a mask, and those that have left it (CR 800.4a).
fn seats_and_left<G: EmitStore + ?Sized>(g: &mut G) -> (u8, u8) {
    let n = crate::exec::seats(g).min(8) as u8;
    let gone = (0..n).fold(0u8, |m, s| m | u8::from(crate::exec::each::left(g, s)) << s);
    (n, gone)
}

/// What one seat is set against another by.
#[derive(Clone, Copy)]
pub(crate) enum Measure<'a> {
    /// Its life total (CR 119.1).
    Life,
    /// The objects passing the filter with that seat as the filter's "you": the
    /// permanents it controls, the cards it owns.
    Count(&'a pf::Filter),
}

/// Whether seat `a`'s measure compares by `cmp` (a `filter::cmp` code) with seat `b`'s
/// plus `lead`: "at least two more than" is `GE` with a lead of 2, "at least two
/// fewer" `LE` with a lead of -2. The one place two seats are set against each other;
/// whether a seat is still in the game is the caller's to ask (CR 800.4a). `cx` gives
/// the filter's source and choices, its own "you" is not read.
pub(crate) fn seat_against<G: EmitStore + ?Sized>(
    g: &mut G,
    (v, prog): (&View<'_>, &dyn Program),
    by: Measure<'_>,
    cx: &FilterCx,
    (a, b): (u8, u8),
    (cmp, lead): (u8, i32),
) -> bool {
    let mut of = |seat: u8| match by {
        Measure::Life => life(g, seat),
        Measure::Count(f) => seat_count(g, (v, prog), f, cx, seat),
    };
    let (n, m) = (of(a), of(b));
    super::compare_counts(n, cmp, m.saturating_add(lead))
}

/// How many objects pass `f` with `seat` as its "you" (CR 109.5).
pub(crate) fn seat_count<G: EmitStore + ?Sized>(
    g: &mut G,
    (v, prog): (&View<'_>, &dyn Program),
    f: &pf::Filter,
    cx: &FilterCx,
    seat: u8,
) -> i32 {
    let cx = FilterCx {
        controller: seat,
        ..*cx
    };
    super::tally(g, v, prog, f, &cx, None)
}

/// Whether the opponents of `ctl` still in the game stand to it by `by` as `c.value`
/// says (`cond::AHEAD` to `cond::NONE_LEVEL`; any other form never holds):
/// [`seat_against`] for some of them or for each.
fn against_opponents<G: EmitStore + ?Sized>(
    g: &mut G,
    at: (&View<'_>, &dyn Program),
    by: Measure<'_>,
    (c, cx, ctl): (&Cond, &FilterCx, u8),
) -> bool {
    // Engine points (CR 603.4): "each opponent" holds for one of them; "more than" for a tie.
    let one_enough = gx_state::mutant::on("standing-one-opponent-is-enough");
    let tie = gx_state::mutant::on("standing-tie-is-more");
    let (cmp, each) = match c.value {
        cond::AHEAD => (cmp::GT, false),
        cond::BEHIND => (cmp::LT, false),
        cond::NONE_LEVEL if !tie => (cmp::LT, true),
        cond::NONE_AHEAD | cond::NONE_LEVEL => (cmp::LE, true),
        _ => return false,
    };
    let (n, gone) = seats_and_left(g);
    let mut others = (0..n).filter(|&s| s != ctl && gone >> s & 1 == 0);
    let mut holds = |s| seat_against(g, at, by, cx, (s, ctl), (cmp, 0));
    if each && !one_enough {
        others.all(&mut holds)
    } else {
        others.any(&mut holds)
    }
}

/// Whether the player the event names (`seat`), or some one player when the row says so, has more
/// of the row's measure than each other player still in the game (CR 102.1, 603.4, 800.4a):
/// [`against_opponents`] with that player in the controller's place, so a tie is nobody's.
fn leads<G: EmitStore + ?Sized>(
    g: &mut G,
    at: (&View<'_>, &dyn Program),
    (c, cx, seat): (&Cond, &FilterCx, Option<u8>),
) -> bool {
    // Engine point (CR 603.4): the ability's controller is asked about in place of the player meant.
    let seat = if gx_state::mutant::on("leads-reads-controller") {
        Some(cx.controller)
    } else {
        seat
    };
    let by = match c.kind {
        cond::OPP_MORE_LIFE => Measure::Life,
        _ => Measure::Count(&c.filter),
    };
    let c = &Cond {
        value: cond::NONE_LEVEL,
        ..*c
    };
    let (n, gone) = seats_and_left(g);
    (0..n).any(|s| {
        gone >> s & 1 == 0
            && seat.is_none_or(|x| x == s)
            && against_opponents(g, at, by, (c, cx, s))
    })
}

/// Whether some opponent of `ctl` still in the game has a count of the objects
/// passing `c`'s filter (read with that seat as "you": the cards it owns, the
/// permanents it controls) that compares as `c` says (CR 102.2, 402.3,
/// 800.4a). Each seat's own count is tested alone.
#[cold]
#[inline(never)]
fn opponent_count<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
    ctl: u8,
) -> bool {
    let (n, gone) = seats_and_left(g);
    let read = |g: &mut G, seat: u8| {
        let cx = FilterCx {
            controller: seat,
            ..*cx
        };
        super::tally(g, v, prog, &c.filter, &cx, None)
    };
    // Engine point: the opponents' counts added up, so two opponents with
    // three cards each are one with six (wrong, CR 102.2).
    if gx_state::mutant::on("some-opponent-sums-the-table") {
        let sum: i32 = (0..n)
            .filter(|&s| s != ctl && gone >> s & 1 == 0)
            .map(|s| read(g, s))
            .sum();
        return super::compare(sum, c.cmp, c.value);
    }
    // Engine point: a seat that left is read like any other, its empty hand
    // an opponent's (wrong, CR 800.4a).
    let departed = gx_state::mutant::on("a-departed-hand-is-empty");
    (0..n).any(|s| {
        s != ctl && (departed || gone >> s & 1 == 0) && super::compare(read(g, s), c.cmp, c.value)
    })
}

/// A seat's life total, 0 for no such seat (CR 119.1).
fn life<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> i32 {
    g.regions()
        .seats
        .get(usize::from(seat))
        .map_or(0, |s| s.life)
}

/// The player `source` directly attacks (CR 508.1b, 506.2), or `None` when
/// it attacks a planeswalker, a battle, or nothing. When `hears_planeswalker`
/// is set (an engine point), reads the defending player instead (including a
/// planeswalker's controller).
fn attacked_player<G: EmitStore + ?Sized>(
    g: &mut G,
    source: u32,
    hears_planeswalker: bool,
) -> Option<u8> {
    if hears_planeswalker {
        let s = crate::control::combat::defended::defending_of_source(g, source);
        return (s != pf::NO_DEFENDING).then_some(s);
    }
    let r = g.regions();
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(source))?;
    let t = crate::exec::each::attacked_by::target(&r, usize::from(si))?;
    (t < crate::exec::SEAT_LIMIT)
        .then(|| u8::try_from(t).ok())
        .flatten()
}

/// Whether the player `source` attacks has the most life of the seats still in
/// the game, or is tied for it (CR 702.105a, 508.1b, 119.1); false when it
/// attacks a planeswalker, a battle, or nothing (CR 508.1b: attacking a
/// planeswalker is not attacking a player). Engine points:
/// `most-life-reads-defending-player` reads the defending player (including a
/// planeswalker's controller); `dethrone-needs-strictly-most` rejects a tie.
fn defender_most_life<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> bool {
    let Some(s) = attacked_player(
        g,
        source,
        gx_state::mutant::on("most-life-reads-defending-player"),
    ) else {
        return false;
    };
    let strict = gx_state::mutant::on("dethrone-needs-strictly-most");
    let (n, gone) = seats_and_left(g);
    let mine = life(g, s);
    !(0..n).any(|o| {
        o != s && gone >> o & 1 == 0 && (life(g, o) > mine || (strict && life(g, o) == mine))
    })
}

/// Whether the player `source` attacks has a count of objects passing `c`'s
/// filter (read with that seat as "you") comparing as `c` says (CR 508.3a,
/// 508.1b, 506.2, 603.2); false when it attacks a planeswalker, a battle, or
/// nothing. Engine points: `defender-count-hears-planeswalker` reads the
/// defending player (including a planeswalker's controller);
/// `defender-count-reads-controller` counts the controller's objects instead.
#[cold]
#[inline(never)]
fn defender_count<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
) -> bool {
    let Some(s) = attacked_player(
        g,
        cx.source,
        gx_state::mutant::on("defender-count-hears-planeswalker"),
    ) else {
        return false;
    };
    let seat = if gx_state::mutant::on("defender-count-reads-controller") {
        cx.controller
    } else {
        s
    };
    let cx = FilterCx {
        controller: seat,
        ..*cx
    };
    super::compare(
        super::tally(g, v, prog, &c.filter, &cx, None),
        c.cmp,
        c.value,
    )
}

/// The defending player of the source (CR 506.2, 508.5), or `None` when there is none.
fn defending<G: EmitStore + ?Sized>(g: &mut G, cx: &FilterCx) -> Option<u8> {
    // Engine point (wrong): the source's controller is asked in place of the defending player.
    if reads_controller() {
        return Some(cx.controller);
    }
    let s = crate::control::combat::defended::defending_of_source(g, cx.source);
    (s != pf::NO_DEFENDING).then_some(s)
}

/// Whether nobody else controls more of the objects passing `c`'s filter than the defending player
/// of the source (CR 506.2, 508.5): [`against_opponents`] with that player in the controller's
/// place. A tie is enough.
#[cold]
#[inline(never)]
fn defender_unbeaten<G: EmitStore + ?Sized>(
    g: &mut G,
    at: (&View<'_>, &dyn Program),
    c: &Cond,
    cx: &FilterCx,
) -> bool {
    // Engine point (wrong): a tie is not enough.
    let value = if gx_state::mutant::on("defending-most-needs-no-tie") {
        cond::NONE_LEVEL
    } else {
        cond::NONE_AHEAD
    };
    let c = &Cond { value, ..*c };
    defending(g, cx)
        .is_some_and(|s| against_opponents(g, at, Measure::Count(&c.filter), (c, cx, s)))
}

/// The defending player of the source, including one who has left the game (CR 506.2, 508.5,
/// 800.4i), for reading last-known seat counters.
fn defending_lki<G: EmitStore + ?Sized>(g: &mut G, cx: &FilterCx) -> Option<u8> {
    // Engine point (wrong): the source's controller is asked in place of the defending player.
    if reads_controller() {
        return Some(cx.controller);
    }
    let s = crate::control::combat::defended::defending_of_source_lki(g, cx.source);
    (s != pf::NO_DEFENDING).then_some(s)
}

/// Whether the defending player of the source has as many counters of a kind as `c` says (CR
/// 122.1, 506.2, 508.5, 800.4i).
#[cold]
#[inline(never)]
fn defender_counters<G: EmitStore + ?Sized>(g: &mut G, c: &Cond, cx: &FilterCx) -> bool {
    let [n, kind] = c.value.to_le_bytes();
    defending_lki(g, cx).is_some_and(|s| {
        let r = g.regions();
        let have = gx_state::event::counter::of_seat(r.seats, r.seat_facts, s.into(), kind);
        super::compare(have.into(), c.cmp, n.into())
    })
}

/// Whether the damage of `ev` was dealt to the defending player of `source`, or of the object it is attached to
/// when `c` says so (CR 506.2, 508.5).
#[cold]
#[inline(never)]
fn damaged_defender<G: EmitStore + ?Sized>(g: &mut G, c: &Cond, source: u32, ev: &Event) -> bool {
    let attacker = match c.value {
        0 => source,
        _ => crate::trigger::attached_of(g.regions().slots, source),
    };
    let seat = crate::control::combat::defended::defending_of_source(g, attacker);
    // Engine point (wrong): the player whose turn it is defends.
    let seat = match gx_state::mutant::on("damaged-defender-is-the-active-player") {
        true => g.regions().turn_plan.active,
        false => seat,
    };
    ev.event_kind() == Some(gx_state::event::EventKind::DamageDealt) && ev.b == u32::from(seat)
}

/// The property `p` (a `filter::prop` code) of the entry in slot `si`.
fn property(v: &View<'_>, si: usize, p: i16) -> Option<i32> {
    let p = u8::try_from(p).ok()?;
    match p {
        prop::POWER => chars::power(v, si).map(i32::from),
        prop::TOUGHNESS => chars::toughness(v, si).map(i32::from),
        prop::MANA_VALUE => chars::get(v, si).map(|e| i32::from(e.mana_value)),
        _ => None,
    }
}

/// Whether `ctl` controls an object passing `c`'s filter whose property
/// (`c.value`) equals the greatest among all objects passing it. With [`cond::OF_SUBJECT`] whether the object that
/// `ev` moves is one of those with the greatest: the move is not written yet, so all stand as they last were (CR 603.10a).
fn highest<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
    (ctl, ev): (u8, Option<&Event>),
) -> bool {
    let (mut best, mut mine) = (None::<i32>, None::<i32>);
    let subject =
        (c.value & cond::OF_SUBJECT != 0).then(|| ev.map_or(0, super::super::event_object));
    // Engine point (CR 603.10a): wrong, whichever object moves, one of them had the greatest.
    let any = gx_state::mutant::on("greatest-moved-is-any");
    let r = g.regions();
    let named = c.filter.only_zone(zone_bit::BATTLEFIELD);
    for (si, s) in r.slots.iter().enumerate() {
        if s.zone == zone::NONE || s.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = chars::get_named(v, named, si) else {
            continue;
        };
        let o = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        let mut cand = chars::candidate(prog, &e, o, &c.filter, Some(s));
        crate::facts::fill_turn_history(&mut cand, &c.filter, &r, si);
        if !pf::test(&c.filter, &cand, cx) {
            continue;
        }
        let Some(n) = property(v, si, c.value & !cond::OF_SUBJECT) else {
            return false;
        };
        best = best.max(Some(n));
        if subject.map_or(e.controller() == ctl, |moved| moved == o || any) {
            mine = mine.max(Some(n));
        }
    }
    best.is_some() && mine == best
}

/// Whether the comparison condition `c` (one of the three kinds above) holds
/// for an ability controlled by `ctl`, `ev` its event.
pub(super) fn holds<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
    (ctl, ev): (u8, Option<&Event>),
) -> bool {
    match c.kind {
        cond::OPP_MORE_LIFE | cond::OPP_MORE_COUNT if c.value == cond::SOME_LEADS => {
            leads(g, (v, prog), (c, cx, None))
        }
        cond::OPP_MORE_LIFE | cond::OPP_MORE_COUNT if c.value == cond::EVENT_LEADS => {
            let that = super::event_seat(g, v, ev);
            that.is_some() && leads(g, (v, prog), (c, cx, that))
        }
        cond::OPP_MORE_COUNT if c.value == cond::DEFENDER_UNBEATEN => {
            defender_unbeaten(g, (v, prog), c, cx)
        }
        cond::DEFENDER_COUNTERS => defender_counters(g, c, cx),
        cond::DAMAGED_DEFENDER => ev.is_some_and(|e| damaged_defender(g, c, cx.source, e)),
        cond::OPP_MORE_LIFE => against_opponents(g, (v, prog), Measure::Life, (c, cx, ctl)),
        cond::OPP_MORE_COUNT => {
            against_opponents(g, (v, prog), Measure::Count(&c.filter), (c, cx, ctl))
        }
        cond::HIGHEST_OF => highest(g, v, prog, c, cx, (ctl, ev)),
        cond::OPP_COUNT => opponent_count(g, v, prog, c, cx, ctl),
        cond::DEFENDER_MOST_LIFE => defender_most_life(g, cx.source),
        cond::DEFENDER_COUNT => defender_count(g, v, prog, c, cx),
        _ => false,
    }
}

/// Engine point (CR 508.5): wrong, the source's controller is asked in place of the defending player.
fn reads_controller() -> bool {
    gx_state::mutant::on("defending-condition-reads-controller")
}
