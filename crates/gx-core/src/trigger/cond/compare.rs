//! `gx-core::trigger::cond::compare`: the conditions that set the controller
//! against the other seats (CR 603.4): [`cond::OPP_MORE_LIFE`] and
//! [`cond::OPP_MORE_COUNT`] ("if an opponent has more life than you", "if an
//! opponent controls more creatures than you") and [`cond::HIGHEST_OF`] ("if
//! you control the artifact with the highest mana value or tied").
//!
//! An opponent who has left the game is no opponent (CR 800.4a, 102.3). A
//! count reads each seat in turn as the filter's "you", on the objects'
//! `chars` entries, phased-out permanents excepted (CR 702.26b). The highest
//! property is read over every object passing the filter, whoever controls it.

use gx_prog::filter::{self as pf, FilterCx, prop};
use gx_prog::spell::{Cond, cond};
use gx_state::event::EmitStore;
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

/// Whether some opponent of `ctl` still in the game has more of the measure
/// than `ctl`: `of` reads it for a seat.
fn opponent_ahead<G: EmitStore + ?Sized>(
    g: &mut G,
    ctl: u8,
    mut of: impl FnMut(&mut G, u8) -> i32,
) -> bool {
    let (n, gone) = seats_and_left(g);
    let mine = of(g, ctl);
    (0..n).any(|s| s != ctl && gone >> s & 1 == 0 && of(g, s) > mine)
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
        super::tally(g, v, prog, &c.filter, &cx, false)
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

/// Whether the player `source` attacks has the most life of the seats still in
/// the game, or is tied for it (CR 702.105a, 508.1b, 119.1); false when it
/// attacks a planeswalker, a battle, or nothing (CR 508.1b: attacking a
/// planeswalker is not attacking a player). Engine points:
/// `most-life-reads-defending-player` reads the defending player (including a
/// planeswalker's controller); `dethrone-needs-strictly-most` rejects a tie.
pub(super) fn defender_most_life<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    source: u32,
) -> bool {
    let s = if gx_state::mutant::on("most-life-reads-defending-player") {
        let s = crate::control::combat::defended::defending_of_source(g, v, source);
        if s == pf::NO_DEFENDING {
            return false;
        }
        s
    } else {
        let r = g.regions();
        let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(source)) else {
            return false;
        };
        let Some(t) = crate::exec::each::attacked_by::target(&r, usize::from(si)) else {
            return false;
        };
        if t >= crate::exec::SEAT_LIMIT {
            return false;
        }
        let Ok(s) = u8::try_from(t) else {
            return false;
        };
        s
    };
    let strict = gx_state::mutant::on("dethrone-needs-strictly-most");
    let (n, gone) = seats_and_left(g);
    let mine = life(g, s);
    !(0..n).any(|o| {
        o != s && gone >> o & 1 == 0 && (life(g, o) > mine || (strict && life(g, o) == mine))
    })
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
/// (`c.value`) equals the greatest among all objects passing it.
fn highest<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
    ctl: u8,
) -> bool {
    let (mut best, mut mine) = (None::<i32>, None::<i32>);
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
        let Some(n) = property(v, si, c.value) else {
            return false;
        };
        best = best.max(Some(n));
        if e.controller() == ctl {
            mine = mine.max(Some(n));
        }
    }
    best.is_some() && mine == best
}

/// Whether the comparison condition `c` (one of the three kinds above) holds
/// for an ability controlled by `ctl`.
pub(super) fn holds<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
    ctl: u8,
) -> bool {
    match c.kind {
        cond::OPP_MORE_LIFE => opponent_ahead(g, ctl, life),
        cond::OPP_MORE_COUNT => opponent_ahead(g, ctl, |g, seat| {
            let cx = FilterCx {
                controller: seat,
                ..*cx
            };
            super::tally(g, v, prog, &c.filter, &cx, false)
        }),
        cond::HIGHEST_OF => highest(g, v, prog, c, cx, ctl),
        cond::OPP_COUNT => opponent_count(g, v, prog, c, cx, ctl),
        _ => false,
    }
}
