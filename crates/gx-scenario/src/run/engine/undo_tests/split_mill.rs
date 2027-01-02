//! Undo, redo, save and load over a mill of more cards than one batch holds, which is one event, and over the
//! trigger that counts the cards of all its batches (CR 101.4, 603.2c, 701.17a).

use super::*;

/// Each of four players mills 41 cards, a batch for each, 30 of them no lands.
const GAME: &str = "scenario saved-around-a-mill-in-batches
cites 701.17a
source cr-rule 701.17a
seats 4
format commander
def \"Card A\" oracle ed5889c9-e524-40c1-9011-7559a992bb1b
def \"Card C\" oracle 28f0765a-de09-4be3-b952-aee75b9ede03
def \"Stand-in Bear\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0
def \"Stand-in Forest\" oracle b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6

[setup]
card p1 battlefield \"Card A\" as @a
card p1 hand \"Card C\" as @c
mana p1 {U}{U}{41}
card p1 library \"Stand-in Bear\" x 10
card p1 library \"Stand-in Forest\" x 33
card p2 library \"Stand-in Forest\" x 43
card p3 library \"Stand-in Forest\" x 43
card p4 library \"Stand-in Bear\" x 20
card p4 library \"Stand-in Forest\" x 23
turn p1 main1
priority p1

[actions]
p1 cast @c x 41 mode 1
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose yes

[expect]
count p4 graveyard 41
count p1 battlefield 31
";

#[test]
fn a_mill_in_batches_and_its_count_are_undone_and_saved() {
    each_action_of(GAME);
}
