//! An ability that taps an untapped creature and then sacrifices its own source (#7090): the source
//! is that creature where there is no other to tap, or where the others have to make the mana (CR
//! 601.2h, 602.2b).

use std::collections::{BTreeMap, BTreeSet};

use gx_compile::layout::types as ty;

use super::given::{End, played};
use super::player::{Ask, Bill};
use super::{CARDS, Draw, Finding, Mode, Pips, STARTS, at, costs, first, walk};

/// `n` payments of the ability on boards of `size` sources, `alone` with no creature among them,
/// and its own source, which makes mana itself in every second one.
fn deal(n: usize, seed: u64, size: usize, alone: bool) -> Vec<(Vec<usize>, usize, Pips)> {
    let (mut draw, mut done) = (Draw(seed), BTreeSet::new());
    while done.len() < n {
        let mut cards: Vec<usize> = (0..size).map(|_| draw.next(super::DRAWN)).collect();
        if alone && cards.iter().any(|&c| CARDS[c].types & ty::CREATURE != 0) {
            continue;
        }
        cards.push(at(["DRUM", "GIFT"][draw.next(2)]));
        let start = draw.next(STARTS.len());
        let costs = costs(&cards, &STARTS[start], Mode::DrumByHand);
        if let Some(&cost) = costs.get(draw.next(costs.len().max(1))) {
            done.insert((cards, start, cost));
        }
    }
    done.into_iter().collect()
}

/// What is wrong by hand, and the questions met.
fn by_hand(dealt: &[(Vec<usize>, usize, Pips)]) -> (Vec<Finding>, u64) {
    let (mut found, mut asked) = (vec![], 0);
    for (cards, start, cost) in dealt {
        let w = walk(cards, &STARTS[*start], Mode::DrumByHand, *cost);
        found.extend(w.found);
        asked += w.asked;
    }
    (found, asked)
}

/// Under automatic payment, with the first and with the last answer of each question: how many of
/// the payments that some way finishes end paid, and the others.
fn automatic(dealt: &[(Vec<usize>, usize, Pips)]) -> (u32, Vec<String>) {
    let (mut paid, mut other) = (0, vec![]);
    for (cards, start, cost) in dealt {
        let (from, mode) = (first(&STARTS[*start], *cost), Mode::Drum);
        let bill = Bill { cards, mode, fixed: false };
        if !bill.finishes(from)[&(from, Ask::Window)] {
            continue;
        }
        for last in [false, true] {
            match played(cards, *start, *cost, mode, last) {
                Some((End::Paid, _)) => paid += 1,
                end => {
                    let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
                    other.push(format!("{end:?} {names:?}{} {cost:?}", STARTS[*start].name));
                }
            }
        }
    }
    (paid, other)
}

/// How often each thing is wrong.
fn counts(found: &[Finding]) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for f in found {
        *out.entry(format!("{} {}", f.kind, f.question)).or_default() += 1;
    }
    out
}

/// CR 118.3, 601.2h, 602.2b, #7090: where the source is the only creature, the ability is offered on
/// each of these boards that can pay for it and on no other, every answer that pays is listed, by
/// hand, and automatic payment finishes each. Beside two sources one listed source loses the
/// payment, next to others that finish it (#6939), and one player who always takes the first or the
/// last answer goes round without end, with a source that has no `{T}`. In a larger deal the listing
/// misses about 3 in 100, where the judge is not sure.
#[test]
fn the_only_creature_is_tapped_first() {
    for (n, size, most) in [(60, 1, 0), (200, 2, 1)] {
        let dealt = deal(n, 5, size, true);
        let (found, asked) = by_hand(&dealt);
        assert!(asked > n as u64 / 2, "{size}: {asked}");
        let mut counts = counts(&found);
        assert!(counts.remove("DEAD source").unwrap_or(0) <= most, "{size}: {counts:?}");
        assert!(counts.is_empty(), "{size}: {counts:?}");
        let (paid, other) = automatic(&dealt);
        let round = other.iter().filter(|o| o.starts_with("Some((Endless")).count();
        assert!(paid as usize > n / 3 && round == other.len() && round <= most, "{size}: {paid}, {other:?}");
    }
}

/// CR 118.3, 601.2h, 602.2b, #7090: beside other creatures, which may have to make the mana, the
/// ability is offered on each of these boards that can pay and on no other; each one offered can be
/// finished by listed answers, and is by automatic payment. Where another creature can be tapped the
/// source is not listed for it: that is the hidden leg. In a larger deal about 2 in 100 of those that
/// need the source tapped stay off the list, where the judge is not sure.
#[test]
fn the_source_is_tapped_where_the_others_make_the_mana() {
    let dealt = deal(300, 5, 2, false);
    let mut counts = counts(&by_hand(&dealt).0);
    counts.retain(|k, _| !k.starts_with("HIDDEN "));
    assert!(counts.is_empty(), "{counts:?}");
    let (paid, other) = automatic(&dealt);
    let lost = other.iter().filter(|o| !o.starts_with("None ")).count();
    assert!(paid > 200 && lost == 0, "{paid}, {other:?}");
}

/// The larger deal, which asserts nothing: prints what is wrong and how often. Set `GX_WINDOW_N`,
/// `GX_WINDOW_SEED`, `GX_WINDOW_CARDS`, and `GX_WINDOW_ALONE` to 1.
#[test]
#[ignore = "minutes"]
fn a_larger_deal() {
    let var = |k: &str, no: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(no);
    let (n, size) = (var("GX_WINDOW_N", 5000) as usize, var("GX_WINDOW_CARDS", 2) as usize);
    let dealt = deal(n, var("GX_WINDOW_SEED", 9), size, var("GX_WINDOW_ALONE", 0) == 1);
    let (found, asked) = by_hand(&dealt);
    for f in &found {
        println!("{} {}: {} {} | {} | {}", f.kind, f.question, f.board, f.cost, f.path, f.answer);
    }
    println!("asked {asked}: {:?}", counts(&found));
    let (paid, other) = automatic(&dealt);
    other.iter().for_each(|o| println!("AUTO {o}"));
    println!("automatic: {paid} paid, {} not", other.len());
}
