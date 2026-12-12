//! A change on the stack alone moves no counted size and no condition (CR
//! 604.3, 611.3a): the pull walks the changed slot and not the members again.

use super::*;
use gx_view::sba_cand::counter;

/// Permanents beside the source of the static.
const OTHERS: u16 = 12;
/// The slot of the object on the stack.
const TOP: u16 = OTHERS + 2;

/// `card` in slot 0 with [`OTHERS`] creatures of seat 0, all read.
fn board(card: u16) -> World {
    let mut w = World::new();
    w.create(0, 0, card);
    for s in 1..=OTHERS {
        w.create(0, u32::from(s), HOST);
    }
    let _ = w.pt(0);
    let _ = w.pull_sba();
    w
}

/// Puts `card` of seat 0 in slot [`TOP`] of `to`.
fn put(w: &mut World, card: u16, to: u8) {
    w.em(Event::zone_move(
        0,
        u32::from(TOP),
        pack_dest(to, Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(card)));
}

fn go(w: &mut World, to: u8, cause: Cause) {
    let o = w.obj(TOP);
    w.em(Event::zone_move(0, o, pack_dest(to, Pos::Top), cause));
}

/// Pulls `chars`: the entries and slots its refresh tested, and the power of
/// the first creature beside the source.
fn cost(w: &mut World) -> (u32, i16) {
    let r = chars::pull(&*w.g, &mut *w.d, &w.p, &mut *w.w).expect("chars");
    let n = match r {
        Pull::Refreshed { entries, .. } => entries,
        _ => 0,
    };
    (n, chars::get(&w.d.view(), 1).expect("slot").power)
}

/// An ability put on the stack, and one that leaves it, walk one slot beside a
/// counted size and beside a condition that counts permanents. A creature that
/// enters walks them all.
#[test]
fn an_ability_on_the_stack_walks_no_member() {
    let others = i16::try_from(OTHERS).expect("small");
    for (card, power) in [(LEGION, 3 + others), (BANNER, 4)] {
        let mut w = board(card);
        for round in 0..3 {
            put(&mut w, HOST, zone::stack(N));
            let (n, p) = cost(&mut w);
            assert!(n < 4, "{card}: put on the stack, {n} tested");
            assert_eq!(p, power, "{card} round {round}");
            assert_eq!(cost(&mut w), (0, power), "{card}: nothing more to read");
            go(&mut w, zone::NONE, Cause::Cease);
            let (n, p) = cost(&mut w);
            assert!(n < 4, "{card}: left the stack, {n} tested");
            assert_eq!(p, power, "{card} round {round}");
        }
        put(&mut w, HOST, zone::battlefield(N));
        let (n, p) = cost(&mut w);
        assert!(n > u32::from(OTHERS), "{card}: a creature enters, {n} tested");
        assert_eq!(p, if card == LEGION { power + 1 } else { power }, "{card}");
    }
}

/// CR 604.3: a spell on the stack with a counted size is sized from the board,
/// although only its own slot changed.
#[test]
fn a_counted_spell_on_the_stack_counts_the_board() {
    let others = i16::try_from(OTHERS).expect("small");
    let mut w = board(LEGION);
    put(&mut w, SWARM, zone::stack(N));
    let _ = cost(&mut w);
    let top = usize::from(TOP);
    assert_eq!(w.pt(top), (1 + others, 1 + others), "on the stack");
    // The spell is walked alone, with a work area that holds nothing.
    *w.w = Scratch::ZERO;
    let o = w.obj(TOP);
    w.em(Event::new(EventKind::AddCounters, 0)
        .with_seat(gx_state::event::SEAT_NONE)
        .with_a(o)
        .with_c(u32::from(counter::CHARGE) | (1 << 8)));
    assert_eq!(w.pt(top), (1 + others, 1 + others), "a counter on it");
    w.leave(1);
    assert_eq!(w.pt(top), (others, others), "a creature dies");
    go(&mut w, zone::battlefield(N), Cause::Resolve);
    // It counts itself, and the other static adds the same number again.
    let n = 1 + others;
    assert_eq!(w.pt(top), (2 * n, 2 * n), "resolved");
}

/// CR 611.3a: an entry that reaches no walked object decides no condition. An
/// ability on the stack asks none, a creature that enters asks.
#[test]
fn an_ability_on_the_stack_decides_no_condition() {
    let mut w = board(BANNER);
    let asked = |w: &mut World| {
        let before = w.p.args.get();
        let _ = cost(w);
        w.p.args.get() - before
    };
    put(&mut w, HOST, zone::stack(N));
    let on = asked(&mut w);
    go(&mut w, zone::NONE, Cause::Cease);
    let off = asked(&mut w);
    put(&mut w, HOST, zone::battlefield(N));
    assert_ne!(asked(&mut w), 0, "a creature enters");
    assert_eq!((on, off), (0, 0), "the stack alone");
}

/// CR 611.3a: once a pull has tested what the conditions read, the next one
/// asks nothing while no event writes any of it. A pass of priority writes
/// none of it, a tap does. A new turn is read by a condition on whose turn it is.
#[test]
fn an_answered_condition_is_not_asked_again() {
    let mut w = World::new();
    w.setup(2);
    w.create(0, 0, SENTRY);
    w.create(1, 2, BYSTANDER);
    let _ = w.pt(0);
    // `ce` alone is pulled from here, so no view takes the tapped bit: a test
    // of the conditions asks whether the bystander is a source.
    w.turn(2, EventKind::Tap);
    assert_eq!(w.pull_ce(), (Pull::Fresh, true), "asked once");
    assert_eq!(w.pull_ce(), (Pull::Fresh, false), "not again");
    w.em(Event::new(EventKind::PriorityTo, 0).with_seat(1));
    assert_eq!(w.pull_ce(), (Pull::Fresh, false), "a pass");
    w.turn(2, EventKind::Untap);
    assert_eq!(w.pull_ce(), (Pull::Fresh, true), "a tap asks");
    w.create(0, 1, TURNER);
    assert_eq!(w.pt(1), (3, 3), "seat 0's turn");
    let _ = (w.pull_ce(), w.pull_ce());
    w.em(Event::new(EventKind::TurnBegin, 0).with_seat(1));
    assert_eq!(w.pt(1), (1, 1), "a new turn is read");
}

/// CR 604.3, 613.4: sources of every seat that count the same types are
/// answered by one pass over the battlefield a walk, each from its own seat.
#[test]
#[cfg(debug_assertions)]
fn one_pass_counts_for_every_source_and_seat() {
    gx_alloc::alone!();
    let mut w = World::new();
    w.setup(4);
    // Seat 0 controls four creatures with its sources, seat 1 three, seat 2 one.
    for (s, (seat, card)) in [
        (0, CROWD),
        (0, SWARM),
        (0, HOST),
        (0, HOST),
        (1, SWARM),
        (1, SWARM),
        (1, HOST),
        (2, CROWD),
    ]
    .into_iter()
    .enumerate()
    {
        w.create(seat, s as u32, card);
    }
    let before = chars::count_passes();
    let _ = w.pt(0);
    assert_eq!(chars::count_passes() - before, 1, "one pass a walk");
    let got = [0, 1, 4, 5, 7].map(|s| chars::get(&w.d.view(), s).expect("slot").power);
    // A crowd is a 1/1 with +1/+1 for each; a swarm is as large as its side.
    assert_eq!(got, [5, 4, 3, 3, 2]);
    w.leave(6);
    assert_eq!((w.pt(4), w.pt(1)), ((2, 2), (4, 4)), "counted again");
}

/// CR 611.3a: a reader that asks whether a pull would do anything gets the kept
/// answer too, so beside a live condition it needs no pull. A write the
/// condition reads takes it back, a pass of priority does not.
#[test]
fn an_answered_board_is_fresh_without_a_pull() {
    let mut w = World::new();
    w.setup(2);
    w.create(0, 0, SENTRY);
    w.create(1, 2, BYSTANDER);
    let _ = w.pt(0);
    let _ = w.pull_sba();
    let fresh = |w: &World| derive::fresh_or_answered(&*w.d, ViewId::Chars);
    assert_eq!(w.pt(0), (3, 3), "untapped");
    assert!(fresh(&w), "nothing was written");
    w.em(Event::new(EventKind::PriorityTo, 0).with_seat(1));
    assert!(fresh(&w), "a pass");
    w.turn(0, EventKind::Tap);
    assert!(!fresh(&w), "the source is tapped");
    assert_eq!(w.pt(0), (1, 1), "and read");
}

/// CR 604.3, 611.3a: a card that is drawn, cast or put into a graveyard walks
/// alone beside a size, or a condition, that counts the battlefield. Beside a
/// count of the zone it enters or leaves every member is walked, and right.
#[test]
fn a_card_in_a_zone_no_count_reads_walks_no_member() {
    let others = i16::try_from(OTHERS).expect("small");
    let (hand, yard) = (zone::hand(0), zone::graveyard(0));
    for (card, base, in_hand, in_yard) in [
        (LEGION, 3 + others, 0, 0),
        (BANNER, 4, 0, 0),
        (HOARDER, 2, 1, 0),
        (MOURNER, 2, 0, 1),
    ] {
        let mut w = board(card);
        put(&mut w, HOST, zone::library(0));
        let _ = cost(&mut w);
        let mut was = base;
        for (to, bonus) in [
            (hand, in_hand),
            (zone::stack(N), 0),
            (yard, in_yard),
            (zone::library(0), 0),
        ] {
            // A draw writes the facet a departed seat marks, too.
            if to == hand {
                let o = w.obj(TOP);
                w.em(Event::draw(0, 0, o));
            } else {
                go(&mut w, to, Cause::Resolve);
            }
            let (n, p) = cost(&mut w);
            assert_eq!(p, base + bonus, "{card}: to zone {to}");
            let wide = n > u32::from(OTHERS);
            assert_eq!(wide, p != was, "{card}: to zone {to}, {n} tested");
            was = p;
        }
    }
}
