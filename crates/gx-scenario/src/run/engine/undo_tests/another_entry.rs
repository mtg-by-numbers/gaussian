//! Undo, fork, save and load as a permanent enters that a text asking for "another" counts
//! (CR 400.7, 603.6a): its own entry is told from the others' after each.

use super::undone_and_forked;

/// The creature is the only one that entered: a load that lost its mark would show it at 5, as if
/// another had.
const GAME: &str = r#"scenario another-entry-undone
cites 400.7
source cr-rule 400.7
seats 4
format commander
def "Lone Giant" oracle 48f7217e-ae11-44bd-ac42-7c8d9dd5dc36

[setup]
card p1 hand "Lone Giant" as @a
card p2 battlefield "Lone Giant" as @c
mana p1 {G}{G}{C}{C}{C}{C}{C}{C}
card p1 library "Filler Card" x 9
card p2 library "Filler Card" x 9
card p3 library "Filler Card" x 9
card p4 library "Filler Card" x 9
turn p1 main1
priority p1

[actions]
p1 cast @a
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
power @a 3
power @c 3
"#;

#[test]
fn an_entry_counted_for_another_is_undone_forked_and_saved() {
    undone_and_forked(GAME, 1);
}
