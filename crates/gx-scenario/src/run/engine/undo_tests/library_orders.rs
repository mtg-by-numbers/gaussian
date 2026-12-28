//! CR 401.4, 401.7: three cards put third from the top of a short library, in every order.

use super::each_action_of;

/// The six orders in which their owner can pick the three; the card picked first ends lowest.
const ORDERS: [[&str; 3]; 6] = [
    ["t", "u", "v"],
    ["t", "v", "u"],
    ["u", "t", "v"],
    ["u", "v", "t"],
    ["v", "t", "u"],
    ["v", "u", "t"],
];

/// The game of the scenario `401/three-real-permanents-put-beneath-a-library-of-one-card-are-ordered-by-their-owner`
/// with `held` cards in the library and the picks of `order`: the cards that were there stay on top
/// (CR 401.7), and the three lie beneath them in the order picked (CR 401.4).
fn text(held: usize, [a, b, c]: [&str; 3]) -> String {
    let root = crate::ledger::root().expect("the repository's files");
    let name = "scenarios/401/three-real-permanents-put-beneath-a-library-of-one-card-are-ordered-by-their-owner.scn";
    let board = std::fs::read_to_string(root.join(name)).expect("the scenario file");
    let old = ["one", "two"];
    let cards: String = old[..held]
        .iter()
        .map(|h| format!("card p2 library \"Filler Card\" as @{h}\n"))
        .collect();
    let above: String = old[..held].iter().map(|h| format!(" @{h}")).collect();
    let board = board
        .replace("card p2 library \"Filler Card\" as @one\n", &cards)
        .replace(
            "p2 choose @u\np2 choose @t\n",
            &format!("p2 choose @{a}\np2 choose @{b}\n"),
        )
        .replace(
            "library p2 @one @v @t @u",
            &format!("library p2{above} @{c} @{b} @{a}"),
        );
    assert!(board.contains(&format!("library p2{above} @{c} @{b} @{a}")));
    assert!(board.contains(&format!("p2 choose @{a}\np2 choose @{b}\n")));
    board
}

#[test]
fn every_order_of_three_cards_in_a_library_of_none_one_or_two_is_reached_undone_and_forked() {
    for held in 0..3 {
        for order in ORDERS {
            each_action_of(&text(held, order));
        }
    }
}

/// CR 120.4d: the floor of 1 life is held against a damage event that also gives life.
#[test]
fn a_life_floor_beside_a_gain_of_the_same_event_is_undone_and_forked() {
    super::each_action_undone_and_forked(
        "120/a-gain-in-the-same-damage-event-is-held-against-the-life-floor-too",
    );
}
