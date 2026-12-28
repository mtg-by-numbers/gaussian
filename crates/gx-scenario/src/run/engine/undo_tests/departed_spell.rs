//! Undo, save and load while the spell of a player who left still asks the others
//! (`gx-core::control::resolve::later`; CR 608.2m, 800.4a).

use super::*;

/// A spell cast with X = 2 offers each opponent X tokens. Its caster is about to leave.
const GAME: &str = "scenario saved-while-the-spell-of-a-player-who-left-asks
cites 608.2m
source cr-rule 608.2m
seats 4
format commander
def \"Card K\" oracle 8e356df5-ca92-4be2-871e-8965c2510fbe

[setup]
card p1 hand \"Card K\" as @k
mana p1 {R}{2}
turn p1 main1
priority p1

[actions]
p1 cast @k x 2
p1 pass
p2 pass
p3 pass
p4 pass
";

const REST: &str = "p2 choose yes
p3 choose no
p4 choose no

[expect]
stack 0
stale @k
count p2 battlefield 2
";

/// The departure is the last answer taken back.
#[test]
fn leaving_while_the_spell_asks_is_undone_and_forked() {
    undone_and_forked(&format!("{GAME}p1 concede\n"), 1);
}

/// The answers after it, given while only the spell's own frame keeps it.
#[test]
fn the_answers_after_the_caster_left_are_undone_and_forked() {
    undone_and_forked(&format!("{GAME}p1 concede\n{REST}"), 3);
}
