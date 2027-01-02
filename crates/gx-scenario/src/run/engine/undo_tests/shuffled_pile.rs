//! CR 701.24a: a shuffled face-down pile is cloaked with each draw of its order, and each action of it is taken back
//! and answered alike.

use super::each_action_of;

/// The six orders of the three cards of the pile, as the two draws that give them.
const DRAWS: [(u32, u32); 6] = [(0, 0), (0, 1), (1, 0), (1, 1), (2, 0), (2, 1)];

#[test]
fn every_order_of_a_shuffled_pile_is_undone_and_forked() {
    let root = crate::ledger::root().expect("the repository's files");
    let name = "scenarios/701/a-real-trick-shuffles-its-pile-so-the-seen-creature-arrives-last.scn";
    let board = std::fs::read_to_string(root.join(name)).expect("the scenario file");
    assert!(
        board.contains("tape pick 3 1\ntape pick 2 1\n"),
        "the board's draws"
    );
    for (a, b) in DRAWS {
        let to = format!("tape pick 3 {a}\ntape pick 2 {b}\n");
        each_action_of(&board.replace("tape pick 3 1\ntape pick 2 1\n", &to));
    }
}
