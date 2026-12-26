//! That a payment ends (CR 601.2g, 601.2h, 605.3a; #7122): at each mana window the judge's plan
//! says how many activations are still to do. Where it can be paid, some answer listed there
//! leaves fewer, so whoever follows those answers has paid after at most that many. A player may
//! always do something pointless too, such as turning {G} into {G}: that number does not fall.
//! An ability announced before its mana is there (CR 602.2b) asks windows of its own. They end: each
//! answer there taps or uses up a source or announces another ability, and none is announced twice
//! before it resolves. So it counts with the windows of the play itself that come after it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{self, Action};

use super::engine::{Payment, Spot};
use super::{Draw, MODES, Mode, Pips, STARTS, Start, at, costs};

/// Sources of every kind but those whose next step is known not to be listed: a source that taps
/// a creature for its cost, and one that uses the graveyard ([`super::known`]).
const FROM: [&str; 12] = [
    "PLINTH", "HUSK", "SPIRE", "WISP", "KILN", "SEED", "LENS", "PEAT", "LEECH", "PRISM", "NOVICE",
    "GROVE",
];

/// The windows met: how many can be paid, and those where no answer leaves fewer activations.
#[derive(Default)]
struct Met {
    paid: u32,
    stay: Vec<String>,
}

/// The mana windows next after `spot`, through what is asked between, by the first answer that
/// leads there; `None` for a payment that is over, with whether it is paid.
fn next(play: &mut Payment, mut spot: Spot) -> Vec<(String, Option<Spot>, bool)> {
    let (stage, mut out) = (play.stage(&mut spot), vec![]);
    let mut open = vec![(spot, None::<String>)];
    let mut inner = BTreeSet::new();
    while let Some((mut s, by)) = open.pop() {
        for (i, c) in play.list(&mut s).into_iter().enumerate() {
            let a = operand::decode(c);
            if matches!(a, Action::Abandon) {
                continue;
            }
            let mut to = play.answer(&s, i);
            let by = by.clone().unwrap_or(format!("{a:?}"));
            if to.asked.kind == DecisionKind::Priority {
                out.push((by, None, play.committed(&to)));
            } else if play.stage(&mut to) != stage {
                out.push((by, None, true));
            } else if to.asked.topic == Topic::Mana && play.deep(&mut to) == 0 {
                out.push((by, Some(to), false));
            } else if to.asked.topic == Topic::Mana {
                let here = format!("{by}{:?}{}", play.seen(&to), play.deep(&mut to));
                if inner.insert(here) {
                    open.push((to, Some(by)));
                }
            } else {
                open.push((to, Some(by)));
            }
        }
    }
    out
}

/// Every mana window that the payment of `cost` can reach.
fn walk(cards: &[usize], start: &Start, (mode, cost): (Mode, Pips), met: &mut Met) {
    let (mut play, mut spot) = Payment::new(cards, cost, mode, start);
    let begins = |&c: &u32| matches!(operand::decode(c), Action::Cast { .. } | Action::Activate { .. });
    let Some(i) = play.list(&mut spot).iter().position(begins) else {
        return;
    };
    let first = play.answer(&spot, i);
    let (mut seen, mut open) = (BTreeSet::new(), VecDeque::from([first]));
    while let Some(mut s) = open.pop_front() {
        if s.asked.topic != Topic::Mana || !seen.insert(format!("{:?}", play.seen(&s))) {
            continue;
        }
        let here = play.number(&mut s);
        let mut least = None;
        let mut said = BTreeMap::new();
        for (by, to, paid) in next(&mut play, s.clone()) {
            let n = match to {
                None => paid.then_some(0),
                Some(mut to) => {
                    let n = play.number(&mut to);
                    open.push_back(to);
                    n
                }
            };
            least = [least, n].into_iter().flatten().min();
            said.insert(by, n);
        }
        let Some(m) = here else { continue };
        met.paid += 1;
        // With none left to do, the payment is over at the next answer.
        if least.is_none_or(|n| n >= m.max(1)) {
            let names: Vec<_> = cards.iter().map(|&c| super::CARDS[c].name).collect();
            let what = format!("{mode:?} {}{} {cost:?}", names.join(" "), start.name);
            met.stay.push(format!("{what}, {m} at {:?}: {said:?}", play.seen(&s)));
        }
    }
}

/// `n` payments with a source that turns any mana into {G} as often as it is paid, and up to one
/// that turns one mana into two; first the board on which that went on for ever.
fn deal(n: usize, seed: u64) -> Met {
    let (mut draw, mut met) = (Draw(seed), Met::default());
    let board = ["SIEVE", "PEAT", "KILN", "CAIRN", "PEAT"].map(at);
    walk(&board, &STARTS[0], (Mode::Plain, (2, 0, 2, 0)), &mut met);
    for _ in 0..n {
        let mut cards = vec![at("SIEVE")];
        let other = [at(FROM[draw.next(FROM.len())]), at("SLUICE")][draw.next(2)];
        for c in [other, at(FROM[draw.next(FROM.len())])] {
            cards.insert(draw.next(cards.len() + 1), c);
        }
        let (start, mode) = (&STARTS[draw.next(STARTS.len())], MODES[draw.next(MODES.len())]);
        let costs = costs(&cards, start, mode);
        if !costs.is_empty() {
            walk(&cards, start, (mode, costs[draw.next(costs.len())]), &mut met);
        }
    }
    met
}

/// CR 601.2g, 605.3a (#7122): at every window that can be paid some answer leaves fewer
/// activations to do, so no payment goes on for ever.
#[test]
fn every_payment_comes_nearer_to_its_end() {
    let met = deal(150, 3);
    println!("{} windows", met.paid);
    assert!(met.paid > 300, "{}", met.paid);
    assert!(met.stay.is_empty(), "{}:\n{}", met.stay.len(), met.stay.join("\n"));
}
