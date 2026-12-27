//! The payment judge's plan, carried out (CR 601.2g, 601.2h, 605.3a, 106.1b; #6705): each step
//! names one ability and the mana it is to add, and played one after the other they pay. A source
//! with a row for each colour is one ability to the judge, so the row has to be told apart.

use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{self, Action};

use super::engine::{Payment, Seen, Spot};
use super::player::{Ask, At, Bill, Move};
use super::{CARDS, Cost, Draw, Mode, Pips, STARTS, at, costs, first};

/// Sources that cost {1}, of one colour a row and of two units, beside what pays for them; and one
/// with a row for each of three colours that taps itself and another creature.
const BOARDS: [&[&str]; 12] = [
    &["LENS", "KEY"],
    &["KEY", "PRISM"],
    &["COMBO", "LENS"],
    &["LENS", "KEY", "COMBO"],
    &["COMBO", "KEY", "PEAT"],
    &["PRISM", "COMBO", "PRISM"],
    &["KEY", "KEY", "LENS", "PRISM"],
    &["BEACON", "HUSK"],
    &["BEACON", "BEACON", "HUSK"],
    &["BEACON", "PEAT", "KEY"],
    &["BEACON", "BEACON", "MOSS", "HUSK"],
    &["BEACON", "CHOIR", "HUSK", "HUSK"],
];

/// A caller, or a question, that is wrong.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fault {
    None,
    /// The first row of the source a step names is activated, listed or not, as by a caller that
    /// reads the name of a joined use.
    FirstRow,
    /// The question leaves this part of a mana ability's cost out, and its yes counts.
    Forgets(Cost),
}

/// Whether a plan carried out pays.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum End {
    Paid,
    Lost,
    /// The window does not list a step that the rules allow, and from which they still pay
    /// ([`allowed`]): the window's fault, as those of [`super::known`] are.
    Hidden,
}

/// Whether the rules allow ability `m` of the board in the window at `spot`, and some way then pays.
fn allowed(b: (&[usize], Mode), cost: Pips, seen: Seen, m: Move) -> bool {
    let (cards, mode) = b;
    let bill = Bill { cards, mode, fixed: false };
    let at = At {
        tapped: seen.tapped,
        gone: seen.gone,
        hand: seen.hand,
        yard: seen.yard,
        life: seen.life,
        marks: seen.marks,
        free: seen.free,
        bound: seen.bound,
        ..first(&STARTS[0], cost)
    };
    let next = bill.moves(at, Ask::Window).into_iter().find(|n| n.0 == m);
    next.is_some_and(|(_, s, ask)| bill.finishes(at)[&(s, ask)])
}

/// Plays the judge's plan for what costs `cost`, and asks for the next step after each. `None` when
/// the judge has no plan.
fn carried(b: (&[usize], usize, Mode), cost: Pips, fault: Fault) -> Option<End> {
    let (cards, start, mode) = b;
    let (mut play, mut spot) = Payment::new(cards, cost, mode, &STARTS[start]);
    let begins = |a| matches!(a, Action::Cast { .. } | Action::Activate { .. });
    take(&mut play, &mut spot, &begins)?;
    let on = On { units: vec![], takes: vec![], begun: false, lost: End::Lost };
    carry(&mut play, spot, ((cards, mode), cost, fault), on)
}

/// Takes the first listed answer that is `want`; `None` when there is none.
fn take(play: &mut Payment, spot: &mut Spot, want: &dyn Fn(Action) -> bool) -> Option<()> {
    let list = play.list(spot);
    let i = list.iter().position(|&c| want(operand::decode(c)))?;
    *spot = play.answer(spot, i);
    Some(())
}

/// What is left of the step under way.
#[derive(Clone)]
struct On {
    /// The mana it is to add, of those types.
    units: Vec<usize>,
    /// The objects its cost takes.
    takes: Vec<u16>,
    begun: bool,
    /// The end if nothing more is found.
    lost: End,
}

/// [`carried`] from `spot` on. No step says which mana of several kinds pays for its ability
/// (CR 118.3a, 602.2b): each listed way is tried.
fn carry(
    play: &mut Payment,
    mut spot: Spot,
    of: ((&[usize], Mode), Pips, Fault),
    mut on: On,
) -> Option<End> {
    let ((cards, mode), cost, fault) = of;
    let forgets = if let Fault::Forgets(c) = fault { Some(c) } else { None };
    while spot.asked.kind != DecisionKind::Priority {
        if on.begun && spot.asked.kind == DecisionKind::Choose && spot.asked.topic != Topic::Mana {
            if play.spends(&mut spot, 0).is_some() {
                let mut end = Some(on.lost);
                for i in 0..play.list(&mut spot).len() {
                    let next = play.answer(&spot, i);
                    end = carry(play, next, of, on.clone());
                    if end == Some(End::Paid) {
                        break;
                    }
                }
                return end;
            }
            // What the step takes comes before what the play's own cost does.
            let mut pick = |&s: &u16| {
                let is = operand::OBJECT_BASE + u32::from(s);
                take(play, &mut spot, &|a| matches!(a, Action::Choose { n } if n == is))
            };
            if on.takes.iter().find_map(&mut pick).is_some() {
                continue;
            }
            let unit = on.units.first().map(|&u| u as u32);
            let picks = |a| matches!(a, Action::Choose { n } if Some(n) == unit);
            if take(play, &mut spot, &picks).is_none() {
                return Some(on.lost);
            }
            on.units.remove(0);
            continue;
        }
        let (next, takes) = match play.planned(&mut spot, forgets) {
            Ok(next) => next,
            // A plan that is lost on the way was none.
            Err(_) => return on.begun.then_some(on.lost),
        };
        (on.begun, on.takes, on.units) = (true, takes, vec![]);
        let went = if let Some(act) = next {
            let (seen, place) = (play.seen(&spot), play.place(act.slot).unwrap());
            let acts = CARDS[cards[usize::from(place)]].acts;
            on.units = Payment::colours(&act.add);
            // A source with a row for each colour has three, and its first is ability 0.
            let joined = acts.len() == 3;
            let row = if fault == Fault::FirstRow && joined { 0 } else { act.ability };
            let can = || allowed((cards, mode), cost, seen, Move::Ability(place, row));
            let is = |a| matches!(a, Action::Mana { slot, ability } if (slot, ability) == (act.slot, row));
            let went = take(play, &mut spot, &is);
            if went.is_none() && can() {
                return Some(End::Hidden);
            }
            went
        } else {
            // Nothing left to make: pay.
            take(play, &mut spot, &|a| matches!(a, Action::Done))
        };
        if went.is_none() {
            return Some(on.lost);
        }
    }
    Some(if play.committed(&spot) { End::Paid } else { on.lost })
}

/// Every cost of up to four pips on every one of [`BOARDS`]: the plans played, and those that did
/// not pay.
fn play_all(fault: Fault) -> (u32, Vec<String>) {
    let (mut played, mut lost) = (0, vec![]);
    for board in BOARDS {
        let cards: Vec<_> = board.iter().map(|c| at(c)).collect();
        for n in 1..625u16 {
            let pip = |k: u32| (n / 5u16.pow(k) % 5) as u8;
            let cost = (pip(0), pip(1), pip(2), pip(3));
            if cost.0 + cost.1 + cost.2 + cost.3 > 4 {
                continue;
            }
            if let Some(end) = carried((&cards, 0, Mode::Plain), cost, fault) {
                played += 1;
                if end != End::Paid {
                    lost.push(said(&cards, 0, Mode::Plain, cost));
                }
            }
        }
    }
    (played, lost)
}

pub fn said(cards: &[usize], start: usize, mode: Mode, cost: Pips) -> String {
    let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
    format!("{mode:?} {}{} {cost:?}", names.join(" "), STARTS[start].name)
}

/// What [`play_dealt`] draws from: sources of any colour and of a combination, that cost mana, life,
/// a creature to tap or to give up, a card or themselves, and what pays for them.
const DEALT: [&str; 20] = [
    "KEY", "COMBO", "TITHE", "TITHE", "LEVY", "LEVY", "LEECH", "LEECH", "HAVEN", "BEACON", "CHOIR",
    "PRISM", "BLOOM", "VAULT", "CAIRN", "PLINTH", "WITCH", "PEAT", "MOSS", "LENS",
];

/// `n` boards of three to five of [`DEALT`], each with two costs about as high as its sources can
/// make, in the ways to pay whose plan is abilities alone: the plans played, how many the engine
/// itself stopped, and those lost.
fn play_dealt(n: u64, seed: u64, fault: Fault) -> (u64, u64, Vec<String>) {
    let (mut draw, mut played, mut lost) = (Draw(seed), 0, vec![]);
    let mut hidden = 0;
    for _ in 0..n {
        let size = 3 + draw.next(3);
        let cards: Vec<_> = (0..size).map(|_| at(DEALT[draw.next(DEALT.len())])).collect();
        let start = draw.next(STARTS.len());
        let mode = [Mode::Plain, Mode::Sacrifice, Mode::Relic][draw.next(3)];
        let costs = costs(&cards, &STARTS[start], mode);
        for _ in 0..costs.len().min(2) {
            let cost = costs[draw.next(costs.len())];
            let Some(end) = carried((&cards, start, mode), cost, fault) else {
                continue;
            };
            played += 1;
            hidden += u64::from(end == End::Hidden);
            if end == End::Lost {
                lost.push(said(&cards, start, mode, cost));
            }
        }
    }
    let n = lost.len();
    println!("{fault:?}: {played} plans, {hidden} not listed, {n} lost");
    (played, hidden, lost)
}

#[test]
fn a_plan_carried_out_step_by_step_pays() {
    let (played, lost) = play_all(Fault::None);
    println!("{played} plans");
    assert!(played > 60, "{played}");
    assert!(lost.is_empty(), "{} of {played}: {lost:?}", lost.len());
}

/// The first row of a source of several, whatever colour the plan needs, does not pay.
#[test]
fn the_first_row_of_a_source_does_not_stand_for_the_others() {
    let (played, lost) = play_all(Fault::FirstRow);
    println!("{} of {played}: {lost:?}", lost.len());
    assert!(lost.iter().any(|l| l.contains("KEY")), "{played}");
    assert!(lost.len() > 10, "{lost:?}");
}

/// CR 118.3, 601.2h, 602.2b: every plan the judge gives on dealt boards can be carried out in the
/// game, with what each step takes.
#[test]
fn every_plan_on_dealt_boards_can_be_carried_out() {
    let (n, seed) = (var("GX_PLAN_BOARDS", 400), var("GX_PLAN_SEED", 11));
    let (played, stopped, lost) = play_dealt(n, seed, Fault::None);
    assert!(played > n / 2 && stopped * 10 < played, "{stopped} of {played}");
    assert!(lost.is_empty(), "{} of {played}:\n{}", lost.len(), lost.join("\n"));
}

/// A yes to a question that leaves a cost out gives plans that cannot be: 2 life of 3 paid twice, a
/// creature tapped twice. So does the first row for another. The boards above show each.
#[test]
fn a_question_that_leaves_a_cost_out_gives_plans_that_are_lost_shard_c() {
    for fault in [
        Fault::Forgets(Cost::TwoLife),
        Fault::Forgets(Cost::Tap(1)),
        Fault::FirstRow,
    ] {
        let (played, _, lost) = play_dealt(1200, 11, fault);
        assert!(lost.len() > 5, "{fault:?}: {} of {played}", lost.len());
    }
}

pub fn var(k: &str, no: u64) -> u64 {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(no)
}
