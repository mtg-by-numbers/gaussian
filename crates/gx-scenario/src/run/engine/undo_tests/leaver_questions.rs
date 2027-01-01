//! Undo, save and load while copies are ordered, the word that says whose copies they are with them
//! (`gx-core::control::resolve::copy_order`; CR 707.10d, 800.4a).

use super::*;

/// Three copies are made and one is placed: the order is asked for the last two.
const GAME: &str = "scenario saved-while-copies-are-ordered
cites 800.4a
source cr-rule 800.4a
seats 4
format commander
def \"Card G\" oracle 9f7d5e1c-bf5b-4ab9-bd6e-2627b4d22b36
def \"Card B\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0
def \"Card S\" oracle 5748ebf1-24e3-499d-ab7c-c2cebd462a24

[setup]
card p2 battlefield \"Card G\" as @g
card p2 battlefield \"Card B\" as @a
card p2 battlefield \"Card B\" as @b
card p2 battlefield \"Card B\" as @c
card p2 hand \"Card S\" as @s
mana p2 {G}
turn p2 main1
priority p2

[actions]
p2 cast @s target @g
p2 pass
p3 pass
p4 pass
p1 pass
p2 order 2
p2 order 1

[expect]
decision p2 priority
count p2 stack 4
";

#[test]
fn the_order_of_copies_is_undone_and_forked() {
    undone_and_forked(GAME, 2);
}

/// The same game, but its last answer is a departure: the player who orders leaves.
#[test]
fn leaving_while_copies_are_ordered_is_undone_and_forked() {
    let at = GAME.find("p2 order 1").expect("the last answer");
    let text = format!("{}p2 concede\n", &GAME[..at]);
    undone_and_forked(&text, 1);
}
