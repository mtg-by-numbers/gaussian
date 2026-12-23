//! The payment judge's plan, carried out (CR 601.2g, 601.2h, 605.3a, 106.1b; #6705): each step
//! names one ability and the mana it is to add, and played one after the other they pay. A source
//! with a row for each colour is one ability to the judge, so the row has to be told apart.

use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{self, Action};

use super::engine::{Payment, Spot};
use super::{CARDS, Mode, Pips, STARTS, at};

/// Sources that cost {1}, of one colour a row and of two units, beside what pays for them.
const BOARDS: [&[&str]; 7] = [
    &["LENS", "KEY"],
    &["KEY", "PRISM"],
    &["COMBO", "LENS"],
    &["LENS", "KEY", "COMBO"],
    &["COMBO", "KEY", "PEAT"],
    &["PRISM", "COMBO", "PRISM"],
    &["KEY", "KEY", "LENS", "PRISM"],
];

/// Plays the judge's plan for a spell of `cost`: whether it is cast, or `None` when the judge has
/// no plan. Asks for the next step after each. With `first_row` it activates the first row
/// of the source a step names, listed or not, as a caller did that read the name of a joined use.
fn carried(cards: &[usize], cost: Pips, first_row: bool) -> Option<bool> {
    let (mut play, mut spot) = Payment::new(cards, cost, Mode::Plain, &STARTS[0]);
    let take = |play: &mut Payment, spot: &mut Spot, want: &dyn Fn(Action) -> bool| {
        let list = play.list(spot);
        let i = list.iter().position(|&c| want(operand::decode(c)))?;
        *spot = play.answer(spot, i);
        Some(())
    };
    take(&mut play, &mut spot, &|a| matches!(a, Action::Cast { .. }))?;
    let mut begun = false;
    while spot.asked.kind != DecisionKind::Priority {
        let next = match play.planned(&mut spot) {
            Ok(next) => next,
            // A plan that is lost on the way was none.
            Err(_) => return begun.then_some(false),
        };
        begun = true;
        let Some(act) = next else {
            // Nothing left to make: pay.
            if take(&mut play, &mut spot, &|a| matches!(a, Action::Done)).is_none() {
                return Some(false);
            }
            continue;
        };
        // Only this source has a row for each colour; its first is ability 0.
        let source = cards[usize::from(play.place(act.slot).unwrap())];
        let joined = CARDS[source].name == "KEY";
        let row = if first_row && joined { 0 } else { act.ability };
        let is = |a| matches!(a, Action::Mana { slot, ability } if (slot, ability) == (act.slot, row));
        if take(&mut play, &mut spot, &is).is_none() {
            // The window does not list what the plan names.
            return Some(false);
        }
        let mut units = Payment::colours(&act.add).into_iter();
        while spot.asked.kind == DecisionKind::Choose && spot.asked.topic == Topic::Plain {
            let unit = units.next().expect("a unit the plan does not name") as u32;
            let picks = |a| matches!(a, Action::Choose { n } if n == unit);
            if take(&mut play, &mut spot, &picks).is_none() {
                return Some(false);
            }
        }
    }
    Some(play.committed(&spot))
}

/// Every cost of up to four pips on every one of [`BOARDS`]: the plans played, and those that did
/// not pay.
fn play_all(first_row: bool) -> (u32, Vec<String>) {
    let (mut played, mut lost) = (0, vec![]);
    for board in BOARDS {
        let cards: Vec<_> = board.iter().map(|c| at(c)).collect();
        for n in 1..625u16 {
            let pip = |k: u32| (n / 5u16.pow(k) % 5) as u8;
            let cost = (pip(0), pip(1), pip(2), pip(3));
            if cost.0 + cost.1 + cost.2 + cost.3 > 4 {
                continue;
            }
            if let Some(paid) = carried(&cards, cost, first_row) {
                played += 1;
                if !paid {
                    let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
                    lost.push(format!("{names:?} {cost:?}"));
                }
            }
        }
    }
    (played, lost)
}

#[test]
fn a_plan_carried_out_step_by_step_pays() {
    let (played, lost) = play_all(false);
    println!("{played} plans");
    assert!(played > 60, "{played}");
    assert!(lost.is_empty(), "{} of {played}: {lost:?}", lost.len());
}

/// The first row of a source of several, whatever colour the plan needs, does not pay.
#[test]
fn the_first_row_of_a_source_does_not_stand_for_the_others() {
    let (played, lost) = play_all(true);
    println!("{} of {played}: {lost:?}", lost.len());
    assert!(lost.iter().any(|l| l.contains("KEY")), "{played}");
    assert!(lost.len() > 10, "{lost:?}");
}
