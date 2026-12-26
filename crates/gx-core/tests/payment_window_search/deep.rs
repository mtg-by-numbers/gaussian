//! Mana abilities announced inside each other (CR 602.2b, 605.3a) until the undo marks run out: what a
//! window lists there can be answered, and a search with an undo mark of its own on the same position
//! is shown the same list (`activate::room`).

use std::collections::BTreeSet;

use gx_core::legal::operand::{self, Action};

use super::engine::Payment;
use super::{Mode, STARTS, at, rows, walk};

/// Positions looked at of each board: enough to stand inside two abilities on each of them.
const MOST: usize = 1_500;

/// The sources, the cost to pay, and how many answers are hidden.
type Case = (&'static [&'static str], (u8, u8, u8, u8), usize);

/// Boards of sources that cost mana and have another part of a cost besides `{T}`, so that each takes a
/// mark, and of sources that make that mana. The number: answers that are hidden there, each a second such
/// ability inside the first before its own mana is there. No other answer is wrong.
const BOARDS: [Case; 2] = [
    (&["TITHE", "LEVY", "TITHE", "LENS", "LENS", "HUSK"], (1, 1, 1, 0), 4),
    (&["LEVY", "LEVY", "KEY", "LENS", "LENS", "HUSK", "MOSS"], (1, 1, 1, 0), 14),
];

#[test]
fn a_window_with_no_mark_left_lists_what_can_be_answered() {
    for (names, cost, _) in BOARDS {
        let cards: Vec<usize> = names.iter().map(|n| at(n)).collect();
        let (mut play, mut spot) = Payment::new(&cards, cost, Mode::Plain, &STARTS[0]);
        let casts = |&c: &u32| matches!(operand::decode(c), Action::Cast { .. });
        let cast = play.list(&mut spot).iter().position(casts).expect("the spell is offered");
        let mut open = vec![play.answer(&spot, cast)];
        let (mut met, mut marks) = (BTreeSet::new(), 0);
        while let Some(mut spot) = open.pop()
            && met.len() < MOST
        {
            let list = play.list(&mut spot);
            if !met.insert((format!("{:?}", play.seen(&spot)), play.deep(&mut spot), list.clone())) {
                continue;
            }
            marks = marks.max(Payment::marks(&spot));
            // The number of an answer is its place in the list that was posed.
            assert_eq!(play.list_marked(&spot), list, "{names:?}: {:?}", spot.asked);
            for i in 0..list.len() {
                let next = play.try_answer(&spot, i).unwrap_or_else(|e| panic!("{names:?}: {e}"));
                match play.answer_marked(&spot, i) {
                    Ok(same) => assert_eq!(same, play.answer_first(&spot, i), "{names:?}: answer {i} of {:?}", spot.asked),
                    // A payment given up is taken back to its own mark, which the engine refuses below a
                    // search's (`rollback::to_mark`): that search has to stop there.
                    Err(e) => assert!(e.contains("NotNewest") && Payment::marks(&next) < Payment::marks(&spot), "{names:?}: under a mark: {e}"),
                }
                // Back at priority the payment is over.
                if Payment::marks(&next) > 0 {
                    open.push(next);
                }
            }
        }
        assert_eq!(marks, 3, "{names:?}: the frames under way never held three marks");
    }
}

#[test]
fn only_a_second_ability_before_its_mana_is_hidden() {
    for (names, cost, most) in BOARDS {
        let cards: Vec<usize> = names.iter().map(|n| at(n)).collect();
        let found = walk(&cards, &STARTS[0], Mode::Plain, cost).found;
        let rows = rows(&found);
        let hidden = |k: &String| matches!(k.as_str(), "HIDDEN source" | "HIDDEN tapping-source");
        assert!(rows.keys().all(hidden) && found.len() <= most, "{names:?}: {rows:#?}");
    }
}
