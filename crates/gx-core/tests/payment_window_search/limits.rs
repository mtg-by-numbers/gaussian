//! Sources whose mana ability costs mana and can be used a number of times only (CR 118.3, 122.1, 602.5b), beside
//! one that untaps to pay (CR 107.6). What such a one leaves is no record of the payment search: the rules code
//! makes the step, and the search goes on from the board after it. Held against the player that knows only the
//! rules, with any number of uses made before that step.

use super::{CARDS, Cost, Draw, Finding, Mode, NO, Start, at, costs, hold, walk};

/// The source with counters.
pub const MARKED: &str = "CINDER";
/// The sources with a limit and one without, of which a board has one, and those that untap.
const LIMITED: [&str; 3] = [MARKED, "COAL", "URN"];
const UNTAPS: [&str; 3] = ["WELL", "WINCH", "CRANK"];
/// What is on the board beside them: mana of each kind, what gives a creature up, and one that needs mana too.
const BESIDE: [&str; 7] = ["LENS", "LENS", "PEAT", "GROVE", "MOSS", "PLINTH", "CENSER"];
const NEEDS: [&str; 2] = ["SLUICE", "KEY"];

/// Whether what permanent `p` has is one ability that adds one of two types, as the engine has it: one for each,
/// of which none is begun before the other has resolved (CR 605.3c).
pub fn one(cards: &[usize], p: u8) -> bool {
    [MARKED, "URN", "SPLIT", "SPLIT2"].contains(&CARDS[cards[usize::from(p)]].name)
}

/// The permanents that the payment starts with tapped: those that untap, a bit each.
pub fn tapped(cards: &[usize]) -> u8 {
    let untaps = |&c: &usize| CARDS[c].acts.iter().any(|a| matches!(a.cost, Cost::Untap(_)));
    (0..).zip(cards).filter(|(_, c)| untaps(c)).fold(0, |m, (p, _)| m | 1 << p)
}

/// A board with `marks` uses.
const fn start(marks: u8) -> Start {
    Start { name: "", hand: 0, yard: 0, free: NO, bound: NO, marks }
}

/// The wrong answers of `n` payments of such boards, and how many questions they asked.
pub fn dealt(n: usize, seed: u64) -> (Vec<Finding>, u64) {
    dealt_of(n, seed, |_| true)
}

/// The same of those boards whose number, from 0, `take` accepts.
fn dealt_of(n: usize, seed: u64, take: fn(usize) -> bool) -> (Vec<Finding>, u64) {
    let (mut draw, mut found, mut asked, mut done) = (Draw(seed), vec![], 0, 0);
    while done < n {
        let mut cards = vec![at(LIMITED[draw.next(LIMITED.len())])];
        cards.insert(draw.next(2), at(UNTAPS[draw.next(UNTAPS.len())]));
        for _ in 0..1 + draw.next(2) {
            cards.insert(draw.next(cards.len() + 1), at(BESIDE[draw.next(BESIDE.len())]));
        }
        if draw.next(3) == 0 {
            cards.insert(draw.next(cards.len() + 1), at(NEEDS[draw.next(NEEDS.len())]));
        }
        let marks = if cards.contains(&at(MARKED)) { 1 + draw.next(3) as u8 } else { 2 };
        let start = start(marks);
        let mode = [Mode::Plain, Mode::Plain, Mode::Sacrifice][draw.next(3)];
        let costs = costs(&cards, &start, mode);
        if costs.is_empty() {
            continue;
        }
        let cost = costs[draw.next(costs.len())];
        let taken = take(done);
        done += 1;
        if !taken {
            continue;
        }
        let mut w = walk(&cards, &start, mode, cost);
        w.found.iter_mut().for_each(|f| f.board += &format!(" with {marks}"));
        asked += w.asked;
        found.extend(w.found);
    }
    (found, asked)
}

/// CR 601.2g, 602.2b, 602.5b: a source used before the step that untaps another has after it every type it
/// adds and the uses it has left: {B} for the {B} that the other costs, then {R}. With the only {G} for a cost
/// of {G} none is listed that spends it. Held where nothing is under way: inside an ability the rules code makes
/// no step, and the older tests say what is listed. The dealt boards are two tests by the parity of their
/// number, each a target of its own (`BUILD.bazel`).
#[test]
fn a_use_before_an_untap_leaves_what_is_left() {
    let (mut found, asked) = dealt_of(60, 13, |i| i % 2 == 0);
    assert!(asked > 600, "{asked}");
    let mut two = |cards: [&str; 3], cost| found.extend(walk(&cards.map(at), &start(2), Mode::Plain, cost).found);
    two([MARKED, "LENS", "WELL"], (1, 1, 0, 0));
    LIMITED.iter().for_each(|l| two([l, "MOSS", "WELL"], (0, 0, 1, 0)));
    holds(found);
}

/// The other half of the dealt boards.
#[test]
fn a_use_before_an_untap_leaves_what_is_left_shard_b() {
    let (found, asked) = dealt_of(60, 13, |i| i % 2 == 1);
    assert!(asked > 600, "{asked}");
    holds(found);
}

/// Fails on a wrong answer of a source with a limit, where nothing is under way.
fn holds(mut found: Vec<Finding>) {
    let limited = |f: &Finding| LIMITED.iter().any(|l| f.answer.starts_with(l));
    found.retain(|f| {
        limited(f) && matches!((f.path.as_str(), f.kind), ("", _) | ("LENS@1.0", "HIDDEN") | ("MOSS@1.0", "DEAD"))
    });
    hold(&found, &[]);
}
