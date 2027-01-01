//! Undo, save and load while the ability of a player who left still asks the others
//! (`gx-core::control::resolve::later`; CR 608.2m, 800.4a).

use super::*;

/// Each player sacrifices a creature. The controller of the ability gave up their own and is about to leave.
const GAME: &str = "scenario saved-while-the-ability-of-a-player-who-left-asks
cites 608.2m
source cr-rule 608.2m
seats 4
format commander
def \"Card M\" oracle 4b1bf05e-753e-4350-a913-894cf3cecc0c
def \"Card B\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0

[setup]
card p1 hand \"Card M\" as @m
mana p1 {B}{2}
card p2 battlefield \"Card B\" as @a2
card p2 battlefield \"Card B\" as @b2
card p3 battlefield \"Card B\" as @a3
card p3 battlefield \"Card B\" as @b3
card p4 battlefield \"Card B\" as @a4
card p4 battlefield \"Card B\" as @b4
turn p1 main1
priority p1

[actions]
p1 cast @m
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose @m
";

const REST: &str = "p2 choose @a2
p3 choose @a3
p4 choose @a4

[expect]
stack 0
zone @a2 graveyard
zone @a3 graveyard
zone @a4 graveyard
";

/// The departure is the last answer taken back.
#[test]
fn leaving_while_the_ability_asks_is_undone_and_forked() {
    undone_and_forked(&format!("{GAME}p1 concede\n"), 1);
}

/// The answers after it, given while only the ability's own frame keeps it.
#[test]
fn the_answers_after_the_departure_are_undone_and_forked() {
    undone_and_forked(&format!("{GAME}p1 concede\n{REST}"), 3);
}

/// CR 603.7d: a delayed ability waits for a death and remembers the spell that made it.
#[test]
fn a_delayed_ability_that_waits_is_undone_and_forked() {
    each_action_undone_and_forked("608/a-red-spells-delayed-damage-is-dealt-by-a-red-source");
}
