//! Undo, save and load while a player orders cards that replacement effects put into their library
//! (`gx-core::control::replace::entry::placing`; CR 401.4).

use super::*;

/// Three creatures would die at one time and go on top: two questions, both in the batch that waits.
const GAME: &str = "scenario saved-while-cards-are-ordered
cites 401.4
source cr-rule 401.4
seats 4
format commander
def \"Card A\" oracle d04a836b-7e42-424d-9600-42a40d0dfccd
def \"Card D\" oracle d057289d-5e28-43d5-8ff3-4a1bc723477d

[setup]
card p2 battlefield \"Card A\" as @a
card p2 battlefield \"Card A\" as @b
card p2 battlefield \"Card A\" as @c
card p1 hand \"Card D\" as @d
mana p1 {2}{W}{W}
turn p1 main1
priority p1

[actions]
p1 cast @d
p1 pass
p2 pass
p3 pass
p4 pass
p2 choose @b
p2 choose @c

[expect]
library p2 @a @c @b
";

#[test]
fn an_order_in_a_library_is_undone_saved_and_loaded() {
    undone_and_forked(GAME, 2);
}

/// The same game, but the player who is asked leaves.
#[test]
fn leaving_at_an_order_is_undone_saved_and_loaded() {
    let at = GAME.find("p2 choose @c").expect("the last answer");
    let text = format!("{}p2 concede\n", &GAME[..at]);
    undone_and_forked(&text, 1);
}
