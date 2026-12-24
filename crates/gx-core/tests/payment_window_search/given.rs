//! An ability that gives up its own source, under automatic payment (CR 601.2g, 601.2h, 602.2b;
//! #6705): the source can be tapped first, for its own mana or for another source's cost, and a
//! player that takes the first or the last answer of every question still finishes.

use gx_core::control::DecisionKind;
use gx_core::legal::operand::{self, Action};

use super::engine::Payment;
use super::player::{Ask, Bill};
use super::{CARDS, Draw, Mode, Pips, STARTS, at, costs, first};

/// What pays: sources of any colour and of a combination that cost mana, life or a creature to tap,
/// those that tap others, and what pays for them.
const DEALT: [&str; 14] = [
    "KEY", "COMBO", "TITHE", "LEVY", "HAVEN", "BEACON", "CHOIR", "LOOM", "PEAT", "MOSS", "LENS",
    "PRISM", "CAIRN", "DOLL",
];

/// How a player ends the payment who takes the last answer of each question that goes on with it,
/// or the first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum End {
    Paid,
    Lost,
    /// Lost after a source that costs mana was used. The engine picks the unit it takes, by the
    /// judge since #7122; an answer listed later can lose the payment as well.
    Picked,
    /// A source with no `{T}` can go on without end.
    Endless,
}

/// The end, and whether the source was tapped before it was given up; `None` when the ability is
/// not offered.
fn played(cards: &[usize], start: usize, cost: Pips, last: bool) -> Option<(End, bool)> {
    let (mut play, mut spot) = Payment::new(cards, cost, Mode::Given, &STARTS[start]);
    let (list, me) = (play.list(&mut spot), 1u8 << (cards.len() - 1));
    let begins = |&c: &u32| matches!(operand::decode(c), Action::Activate { .. });
    spot = play.answer(&spot, list.iter().position(begins)?);
    let costed = |t: u8| {
        let fee = |&(i, &c): &(usize, &usize)| t >> i & 1 != 0 && CARDS[c].acts.iter().any(|a| a.pay > 0);
        cards.iter().enumerate().any(|x| fee(&x))
    };
    let (mut tapped, mut picked) = (false, false);
    for _ in 0..60 {
        if spot.asked.kind == DecisionKind::Priority {
            let end = match (play.committed(&spot), picked) {
                (true, _) => End::Paid,
                (_, true) => End::Picked,
                _ => End::Lost,
            };
            return Some((end, tapped));
        }
        let list = play.list(&mut spot);
        let on = |&c: &u32| !matches!(operand::decode(c), Action::Abandon);
        let i = if last { list.iter().rposition(on) } else { list.iter().position(on) };
        spot = play.answer(&spot, i.unwrap_or(0));
        let now = play.seen(&spot).tapped;
        (tapped, picked) = (tapped || now & me != 0, picked || costed(now));
    }
    Some((End::Endless, tapped))
}

/// `n` boards of one to three of [`DEALT`] and the source, each with one of its costs that some
/// way pays, by a player of each kind: how many were offered, in how many the source was seen
/// tapped, and those not paid or not offered.
fn deal(n: u32, seed: u64) -> (u32, u32, Vec<String>) {
    let (mut draw, mut offered, mut early, mut lost) = (Draw(seed), 0, 0, vec![]);
    for _ in 0..n {
        let size = 1 + draw.next(3);
        let mut cards: Vec<_> = (0..size).map(|_| at(DEALT[draw.next(DEALT.len())])).collect();
        cards.push(at("GIFT"));
        let start = draw.next(STARTS.len());
        let costs = costs(&cards, &STARTS[start], Mode::Given);
        let Some(&cost) = costs.get(draw.next(costs.len().max(1))) else {
            continue;
        };
        let (mode, from) = (Mode::Given, first(&STARTS[start], cost));
        let bill = Bill { cards: &cards, mode, fixed: false };
        if !bill.finishes(from)[&(from, Ask::Window)] {
            continue;
        }
        let names = || cards.iter().map(|&c| CARDS[c].name).collect::<Vec<_>>().join(" ");
        for last in [false, true] {
            let Some((end, tapped)) = played(&cards, start, cost, last) else {
                lost.push(format!("Hidden {}{} {cost:?}", names(), STARTS[start].name));
                break;
            };
            (offered, early) = (offered + 1, early + u32::from(tapped));
            if end != End::Paid {
                let which = if last { "last" } else { "first" };
                let (names, start) = (names(), STARTS[start].name);
                lost.push(format!("{end:?} {which} {names}{start} {cost:?}"));
            }
        }
    }
    (offered, early, lost)
}

/// The most payments of the draw that end so, and the issue each waits for. A repair lowers its
/// row; nothing raises one, but for more payments: the ability on the 151 boards that hid it is
/// offered, and of these 302 payments 17 end so (2 lost, 15 picked).
const KNOWN: [(&str, usize, &str); 4] = [
    ("Hidden", 0, "some way pays and the ability is not offered"),
    ("Lost", 12, "#6939: what to sacrifice for mana is not judged"),
    ("Picked", 79, "after a source that costs mana, #7122 behind it: the cause is not traced"),
    ("Endless", 0, "none"),
];

#[test]
fn the_payer_finishes_an_ability_whose_source_can_be_tapped_first() {
    let (offered, early, lost) = deal(3000, 5);
    assert!(offered > 5000 && early > 4000, "{offered} offered, {early} tapped first");
    for (kind, most, why) in KNOWN {
        let now: Vec<_> = lost.iter().filter(|l| l.starts_with(kind)).collect();
        assert!(now.len() <= most, "{kind}: {} > {most} ({why}): {now:#?}", now.len());
    }
}
