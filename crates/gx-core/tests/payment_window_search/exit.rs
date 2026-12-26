//! Every payment can be left (CR 601.2h, 602.2b, 118.3, 734.1; #7139): from each position that listed
//! answers reach in a payment, some run of listed answers leads back to priority, and the engine
//! takes every answer that it lists. The engine is walked alone: what an answer is worth is the
//! rest of the search's question.

use std::collections::{BTreeMap, BTreeSet};

use gx_core::control::DecisionKind;
use gx_core::legal::operand::{self, Action};

use super::engine::{Payment, Spot};
use super::{CARDS, Mode, STARTS, Start, at};
use super::given::{End, played};

/// Sources that give up a creature or an artifact, that cost mana, and that do neither.
const SOURCES: [&str; 9] = [
    "FEN", "SPIRE", "CENSER", "CAIRN", "SIEVE", "LEECH", "LENS", "HUSK", "BLOOM",
];
const COSTS: [(u8, u8, u8, u8); 6] = [
    (0, 0, 0, 1),
    (0, 0, 1, 0),
    (0, 0, 2, 0),
    (1, 0, 1, 1),
    (0, 1, 1, 0),
    (1, 1, 0, 1),
];

/// What the walks met: payments begun, positions, those that no run of answers leaves, and the
/// answers that the engine lists and refuses.
#[derive(Default)]
struct Met {
    begun: u32,
    positions: usize,
    shut: Vec<String>,
    refused: Vec<String>,
    /// The walk's own fault: it does not see the answers that end a payment, by paying or by giving up.
    blind: bool,
}

/// Walks every listed answer of the payment that `cards` and `cost` begin.
fn walk(
    cards: &[usize],
    mode: Mode,
    cost: (u8, u8, u8, u8),
    begin: &Start,
    met: &mut Met,
) {
    let (mut play, mut start) = Payment::new(cards, cost, mode, begin);
    let begins = |&c: &u32| matches!(operand::decode(c), Action::Activate { .. } | Action::Cast { .. });
    let Some(i) = play.list(&mut start).iter().position(begins) else {
        return;
    };
    met.begun += 1;
    let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
    let mut ids = BTreeMap::new();
    let (mut from, mut out): (Vec<Vec<usize>>, Vec<usize>) = (vec![], vec![]);
    let mut open: Vec<(Spot, usize)> = vec![];
    let mut enter = |play: &mut Payment, mut s: Spot, back: Option<usize>, open: &mut Vec<_>| {
        let list = play.list(&mut s);
        let key = (Payment::objects(&s), format!("{:?} {:?} {:?} {list:?}", play.seen(&s), s.asked.kind, s.asked.topic));
        let new = from.len();
        let id = *ids.entry(key).or_insert(new);
        if id == new {
            from.push(vec![]);
            open.push((s, id));
        }
        from[id].extend(back);
    };
    let first = play.answer(&start, i);
    if first.asked.kind == DecisionKind::Priority {
        return;
    }
    enter(&mut play, first, None, &mut open);
    while let Some((mut s, id)) = open.pop() {
        let list = play.list(&mut s);
        for (i, &c) in list.iter().enumerate() {
            if met.blind && matches!(operand::decode(c), Action::Abandon | Action::Done) {
                continue;
            }
            match play.try_answer(&s, i) {
                Ok(t) if t.asked.kind == DecisionKind::Priority => out.push(id),
                Ok(t) => enter(&mut play, t, Some(id), &mut open),
                Err(e) => met.refused.push(format!("{names:?} {cost:?}: {e}")),
            }
        }
    }
    let mut leaves: BTreeSet<usize> = out.iter().copied().collect();
    while let Some(id) = out.pop() {
        out.extend(from[id].iter().filter(|&&f| leaves.insert(f)));
    }
    met.positions += from.len();
    let shut = (0..from.len()).filter(|i| !leaves.contains(i)).count();
    if shut > 0 {
        met.shut.push(format!("{names:?} {cost:?}: {shut} of {}", from.len()));
    }
}

/// Every board of one or two of [`SOURCES`] beside what is paid for, at each of [`COSTS`]. In
/// [`Mode::ByHand`] that is an ability that sacrifices its source, an artifact creature with
/// "{1}: Add {G}".
fn every_board(mode: Mode, blind: bool) -> Met {
    let mut met = Met {
        blind,
        ..Met::default()
    };
    let own = (mode == Mode::ByHand).then(|| at("GOLEM"));
    let board = |cards: &[usize]| cards.iter().copied().chain(own).collect::<Vec<_>>();
    for (i, a) in SOURCES.iter().enumerate() {
        for cost in COSTS {
            walk(&board(&[at(a)]), mode, cost, &STARTS[0], &mut met);
            for b in &SOURCES[i..] {
                walk(&board(&[at(a), at(b)]), mode, cost, &STARTS[0], &mut met);
            }
        }
    }
    met
}

#[test]
fn every_payment_can_be_left() {
    for mode in [Mode::ByHand, Mode::Relic, Mode::Plain, Mode::Convoke] {
        let met = every_board(mode, false);
        println!("{mode:?}: {} payments, {} positions", met.begun, met.positions);
        assert!(met.shut.is_empty(), "{mode:?}: {:?}", met.shut);
        assert!(met.refused.is_empty(), "{mode:?}: {:?}", met.refused);
        assert!(met.begun >= 5, "{mode:?}: {}", met.begun);
    }
}

/// A cost that sacrifices a creature can take its own source when that is the only creature. The
/// payment around a mana ability is not one that this cost has to keep the source for: counted so,
/// "{1}: Add {G}" took {G} for its own cost, and automatic payment ran it until the step was full.
#[test]
fn automatic_payment_ends_when_the_source_is_the_creature_to_sacrifice() {
    let mut met = Met::default();
    let cards = ["BLOOM", "SIEVE", "COMBO", "HUSK"].map(at);
    walk(&cards, Mode::Chosen, (0, 1, 2, 0), &STARTS[2], &mut met);
    println!("{} payments, {} positions", met.begun, met.positions);
    assert_eq!(met.begun, 1);
    let end = played(&cards, 2, (0, 1, 2, 0), Mode::Chosen, false);
    assert_eq!(end.map(|e| e.0), Some(End::Paid));
    assert!(met.refused.is_empty(), "{:?}", met.refused);
    assert!(met.shut.is_empty(), "{:?}", met.shut);
}

/// The walk sees a window that hides the ways out.
#[test]
fn a_payment_nobody_can_leave_is_seen() {
    let met = every_board(Mode::ByHand, true);
    println!("{:?}", met.shut);
    assert!(!met.shut.is_empty());
}
