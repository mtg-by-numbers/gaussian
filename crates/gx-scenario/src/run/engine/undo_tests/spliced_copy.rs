//! Undo, fork, save and load while a copy of a spliced spell is made, aimed and resolved after its
//! original was countered (CR 707.10, 702.47a).

use super::undone_and_forked;

const GAME: &str = r#"scenario a-copy-of-a-spliced-spell-undone
cites 707.10 707.10c
source cr-rule 707.10
seats 4
format commander
tag target stack copy oracle multiplayer
def "Card A" oracle e65a8ab8-84a7-4fe2-b009-ceb87bec6b4e
def "Card B" oracle fb98f6b7-5986-4c5d-98fc-e5c4106f48bf
def "Card C" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0

[setup]
card p1 hand "Card A" as @host
card p1 hand "Card A" as @splice
card p2 battlefield "Card B" as @mage counter level 2
card p2 battlefield "Card C" as @bear
card p2 battlefield "Card C" as @other
mana p1 {2}{R}{R}
mana p2 {U}{U}
card p1 library "Filler Card" x 5
card p2 library "Filler Card" x 5
card p3 library "Filler Card" x 5
card p4 library "Filler Card" x 5
turn p1 main1
priority p1

[actions]
p1 cast @host
p1 choose @splice
p1 choose p2
p1 choose @bear
p1 pass
p2 activate @mage ability 1 target @host
p2 pass
p3 pass
p4 pass
p1 pass
p2 choose p3
p2 choose @bear
p1 op COUNTER @host
p1 pass
p2 pass
p3 pass
p4 pass
[expect]
life p3 38
life p2 40
zone @bear graveyard
zone @other battlefield
count p1 stack 0
"#;

/// The answer that gives the copy its last target, and what follows it.
const AFTER: &str = "p2 choose @bear\n";

/// The copy up to its first target, from the pass before the ability that makes it. The answers
/// that end a cast or give a copy, spliced or not, its last target are not taken back here: they
/// close a mark of the game, which the logging journal of these tests refuses under a newer one
/// (`close_mark_logged`).
#[test]
fn a_copy_of_a_spliced_spell_is_made_undone_saved_and_loaded() {
    let (made, _) = GAME.split_once(AFTER).expect("the copy's last target");
    let end = "[expect]\nzone @bear battlefield\nlife p3 40\ndecision p2 choose\n";
    undone_and_forked(&format!("{made}{end}"), 7);
}

/// The original is countered, and the copy resolves with the spliced text.
#[test]
fn a_copy_of_a_spliced_spell_resolves_undone_saved_and_loaded() {
    undone_and_forked(GAME, 5);
}
