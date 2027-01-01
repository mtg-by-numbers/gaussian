//! Undo, fork, save and load between the answers of a cost part: cards shown and energy paid for the
//! announced X (`gx-core::control::activate::xcost`), energy equal to a number, and a ward's blight
//! (CR 107.3a, 107.14, 702.21a, 734.1).

use super::*;

const SHOWN: [&str; 2] = [
    "scenario a-real-creature-shows-x-blue-cards-and-asks-for-x
cites 107.3 602.2b
source cr-rule 107.3
seats 4
format duel
tag activate x cost oracle multiplayer
def \"Stand-in Seer\" oracle 196cacb0-a26a-4540-9143-57867a638085
def \"Stand-in Blue\" oracle 837182db-1bf3-4a2c-bd01-1af9d9873561
def \"Stand-in Red\" oracle 4457ed35-7c10-48c8-9776-456485fdf070
def \"Stand-in Bear\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0
[setup]
card p1 battlefield \"Stand-in Seer\" as @m
card p1 hand \"Stand-in Blue\" as @a
card p1 hand \"Stand-in Blue\" as @b
card p1 hand \"Stand-in Red\" as @c
card p2 hand \"Stand-in Bear\" as @s
mana p1 {C}{C}
mana p2 {C}{G}{C}
card p1 library \"Filler Card\" x 6
card p2 library \"Filler Card\" x 6
card p3 library \"Filler Card\" x 6
card p4 library \"Filler Card\" x 6
turn p2 main1
priority p2

[actions]
p2 cast @s
p2 pass
p3 pass
p4 pass
p1 activate @m ability 0
p1 choose 2
p1 choose target @s
p1 choose @a
p1 choose @b
",
    "
[expect]
zone @m graveyard
zone @a hand
zone @b hand
",
];

const ENERGY: [&str; 2] = [
    "scenario a-real-creature-draws-for-the-energy-paid-as-x
cites 107.14
source cr-rule 107.14
seats 4
format duel
tag activate x cost energy oracle multiplayer
def \"Stand-in Sphinx\" oracle 9b8f6c6a-49a1-4061-a2c4-5be612e138fa
[setup]
card p1 battlefield \"Stand-in Sphinx\" as @m
energy p1 3
mana p1 {W}{U}{U}
card p1 library \"Filler Card\" x 6
card p2 library \"Filler Card\" x 6
card p3 library \"Filler Card\" x 6
card p4 library \"Filler Card\" x 6
turn p1 main1
priority p1

[actions]
p1 activate @m ability 0
p1 choose 2
",
    "
[expect]
energy p1 1
tapped @m
",
];

const VALUE: [&str; 2] = [
    "scenario a-real-spell-takes-a-permanent-for-its-mana-value-in-energy
cites 107.14 118.12
source cr-rule 107.14
seats 4
format duel
tag cost energy control oracle multiplayer
def \"Stand-in Coup\" oracle c246cdb4-2fd8-487e-944e-3e52fbd1bbaa
def \"Stand-in Giant\" oracle 342199e0-15b6-4824-83da-25caef2592b3
[setup]
card p1 hand \"Stand-in Coup\" as @s
card p2 battlefield \"Stand-in Giant\" as @x
energy p1 1
mana p1 {C}{C}{C}{U}{U}
card p1 library \"Filler Card\" x 6
card p2 library \"Filler Card\" x 6
card p3 library \"Filler Card\" x 6
card p4 library \"Filler Card\" x 6
turn p1 main1
priority p1

[actions]
p1 cast @s target @x
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose 1
",
    "
[expect]
energy p1 1
controller @x p1
",
];

const THREE: [&str; 2] = [
    "scenario a-creature-of-two-colours-pays-one-part-of-three
cites 118.3 602.2b
source cr-rule 118.3
seats 4
format duel
tag activate cost sacrifice oracle multiplayer
def \"Stand-in Wizard\" oracle 6452873b-1bb2-44b3-b630-88f15962b6e8
def \"Stand-in Vampire\" oracle fcedc288-5e27-45a2-a07b-06c7aa7a9230
def \"Stand-in Soldier\" oracle 39780477-01ba-40c6-8fe6-2178efb10b92
def \"Stand-in Rat\" oracle bca13a12-6723-4a5e-8f1b-21646a8b3e7e
[setup]
card p1 battlefield \"Stand-in Wizard\" as @m
card p1 battlefield \"Stand-in Vampire\" as @v
card p1 battlefield \"Stand-in Soldier\" as @s
card p1 battlefield \"Stand-in Rat\" as @r
mana p1 {C}{C}{U}
card p1 library \"Filler Card\" x 6
card p2 library \"Filler Card\" x 6
card p3 library \"Filler Card\" x 6
card p4 library \"Filler Card\" x 6
turn p1 main1
priority p1

[actions]
p1 activate @m ability 0
p1 choose @v
p1 choose @s
p1 choose @m
",
    "
[expect]
zone @m graveyard
zone @v graveyard
zone @s graveyard
zone @r battlefield
",
];

const BLIGHT: [&str; 2] = [
    "scenario a-real-ward-is-paid-with-a-blight-on-the-casters-creature
cites 702.21a 701.68a
source cr-rule 702.21a
seats 4
format duel
tag ward cost keyword oracle multiplayer
def \"Stand-in Goblin\" oracle e3cd53c1-86bd-4177-adb0-a1fa693b44c6
def \"Stand-in Giant\" oracle 342199e0-15b6-4824-83da-25caef2592b3
def \"Stand-in Red\" oracle 4457ed35-7c10-48c8-9776-456485fdf070
[setup]
card p1 battlefield \"Stand-in Goblin\" as @m
card p2 battlefield \"Stand-in Giant\" as @x
card p2 battlefield \"Stand-in Giant\" as @y
card p2 hand \"Stand-in Red\" as @s
life p2 20
mana p2 {R}
card p1 library \"Filler Card\" x 6
card p2 library \"Filler Card\" x 6
card p3 library \"Filler Card\" x 6
card p4 library \"Filler Card\" x 6
turn p2 main1
priority p2

[actions]
p2 cast @s target @m
p2 pass
p3 pass
p4 pass
p1 pass
p2 choose 1
p2 choose @x
",
    "
[expect]
counter @x -1/-1 2
counter @y -1/-1 0
stack 2
",
];

/// The whole play undone, and each of its `asks` answers before the last taken back, forked and given: the
/// last ends the play, whose own mark is older than one opened here.
fn undone([play, end]: [&str; 2], asks: usize) {
    super::paid_beside::undone_game(&format!("{play}{end}"));
    let open = play.trim_end().rfind('\n').expect("a last answer");
    undone_and_forked(&play[..=open], asks);
}

/// CR 107.3a, 601.2b: X, its target, and each of the two cards shown for it.
#[test]
fn each_answer_of_a_cost_that_shows_x_cards_is_undone_and_forked() {
    undone(SHOWN, 3);
}

/// CR 107.14: X, and the energy taken for it.
#[test]
fn energy_paid_as_x_is_undone_and_forked() {
    undone(ENERGY, 1);
}

/// CR 118.12: the payment of as much energy as a mana value.
#[test]
fn energy_paid_for_a_mana_value_is_undone_and_forked() {
    undone(VALUE, 1);
    undone_and_forked(&VALUE.concat(), 1);
}

/// CR 118.3, 603.2c: each creature picked for the three parts of one action, and the move of all.
#[test]
fn parts_that_one_action_pays_are_undone_and_forked() {
    undone(THREE, 2);
}

/// CR 702.21a, 701.68a: the payment of a ward, and the creature that takes its counters.
#[test]
fn a_blight_paid_for_a_ward_is_undone_and_forked() {
    undone(BLIGHT, 1);
}
