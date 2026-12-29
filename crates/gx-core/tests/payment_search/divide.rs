//! A cost that is paid with permanents or with cards of the graveyard, some of each (CR 702.167a) or all
//! of one (CR 701.61a): the search says what trying everything says of the ways to divide it, each
//! written out as a table of its own.

use gx_core::payment::search::{Answer, Plan, search};
use gx_core::payment::table::{Goes, Own, Play, Split, Zone};

use super::deal::{Deck, Table};
use super::slow::Slow;
use super::{number, replay, truth};

/// The parts of a cost of `n`: `perms` permanents out of `field`, the rest cards out of `yard`.
fn parts((field, yard): (u32, u32), (perms, cards): (u8, u8), goes: Goes) -> Vec<Own> {
    let part = |set, from, n, goes| Own { set, from, n, goes };
    vec![
        part(field, Zone::Field, perms, goes),
        part(yard, Zone::Yard, cards, Goes::Away),
    ]
}

#[test]
fn it_tries_every_way_to_divide_a_cost() {
    let (first, n) = (number("GX_PAY_SEED", 0), number("GX_PAY_TABLES", 4_000));
    // Paid, not, neither said; paid only with permanents, only with cards, only with some of each.
    let mut seen = [0u32; 6];
    for seed in first..first + n {
        let d = &mut Deck::new(seed ^ 0xd1f1de);
        let mut t = match d.often(50) {
            true => Table::deal(seed, 6),
            false => Table::rare(seed, 6),
        };
        let any = |d: &mut Deck| u32::from(d.below(64)) | u32::from(d.below(64));
        let all = (1u32 << t.seat.objs) - 1;
        let sets = (any(d) & all & t.seat.field, any(d) & all);
        // A forage gives up one permanent or exiles more cards; a craft exiles any of both.
        let (either, most) = (d.often(40), 1 + d.below(3));
        let goes = if either { Goes::Yard } else { Goes::Away };
        (t.delve, t.power, t.near) = (0, None, None);
        let ways: Vec<(u8, u8)> = match either {
            true => vec![(0, most), (1, 0)],
            false => (0..=most).map(|n| (n, most - n)).collect(),
        };
        let of = |own| {
            let mut whole = t.clone();
            whole.own = own;
            whole
        };
        let table = |&way: &(u8, u8)| of(parts(sets, way, goes));
        let truths: Vec<_> = ways.iter().map(|w| truth(&table(w))).collect();
        let whole = of(parts(sets, (if either { 1 } else { most }, most), goes));
        let split = Split {
            at: 0,
            either,
            field: None,
        };
        let play = Play {
            split: Some(split),
            ..whole.play()
        };
        let (ask, mut plan) = (whole.ask(&play), Plan::EMPTY);
        let told = search(&ask, Some(&mut plan)).answer;
        let paid = |w: usize| truths[w] == Some(Slow::Paid);
        let none = truths.iter().all(|t| *t == Some(Slow::Not));
        let some = (0..ways.len()).any(paid);
        assert!(!(some && told == Answer::No), "{seed}: {ways:?} {truths:?}\n{t}");
        assert!(!(none && told == Answer::Yes), "{seed}: {ways:?} {truths:?}\n{t}");
        if told == Answer::Yes {
            let way = plan.own[0].count_ones() as u8;
            let way = ways.iter().find(|w| w.0 == way).expect("one of the ways");
            let t = table(way);
            let end = replay::replay(&t.ask(&t.play()), t.state.field, &plan);
            assert_eq!(end, Ok(()), "{seed}: {way:?}\n{t}");
        }
        seen[match told {
            Answer::Yes => 0,
            Answer::No => 1,
            Answer::Limit(_) => 2,
        }] += 1;
        let last = ways.len() - 1;
        let only = |of: &dyn Fn(usize) -> bool| some && (0..=last).all(|w| paid(w) == (paid(w) && of(w)));
        seen[3] += u32::from(only(&|w| w == last));
        seen[4] += u32::from(only(&|w| w == 0));
        seen[5] += u32::from(only(&|w| w != 0 && w != last));
    }
    let [yes, no, limit, perms, cards, both] = seen;
    println!(
        "{n} tables: {yes} paid, {no} not, {limit} not known; paid only with permanents {perms}, only \
         with cards {cards}, only with some of each {both}"
    );
    let n = n as u32;
    assert!(yes > n / 10 && no > n / 5 && perms > n / 50 && cards > n / 50 && both > n / 400);
}
