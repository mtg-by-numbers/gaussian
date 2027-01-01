//! Undo, fork, save and load at a draw that is not the first of its player's draw step, when the
//! `Step` frame holds how many cards were drawn before the step (CR 504.1, 614.6, 616.1).

use super::undone_and_forked;

/// Two permanents of p1 make each draw two, except the first of p1's draw step. p1 draws in the
/// upkeep and again in the draw step, and orders the two each time.
const GAME: &str = r#"scenario later-draws-undone
cites 504.1 614.6
source cr-rule 504.1
seats 4
format commander
tag replacement draw turn oracle multiplayer
def "Card A" oracle d5c4d36c-54b3-4149-906b-a57a670260fc
def "Card B" oracle 1c9e1f75-73f0-4846-b53f-458a0984b1bb
def "Card C" oracle c81ca8ff-92f3-481e-82f7-0673b6c74ea0
def "Card D" oracle b2c6aa39-2d2a-459c-a555-fb48ba993373

[setup]
card p1 battlefield "Card A" as @a
card p1 battlefield "Card B" as @b
card p1 hand "Card C" as @one
card p1 battlefield "Card D" as @isle
card p1 library "Filler Card" x 20
card p2 library "Filler Card" x 9
card p3 library "Filler Card" x 9
card p4 library "Filler Card" x 9
autopay
turn p1 upkeep number 5
priority p1

[actions]
p1 op DRAW p1 1
p1 choose @a
p1 pass
p2 pass
p3 pass
p4 pass
p1 cast @one
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose @b

[expect]
count p1 hand 9
"#;

#[test]
fn a_later_draw_is_undone_and_forked() {
    undone_and_forked(GAME, 1);
}

/// p1 makes the same effect twice, "the next time you would draw a card this turn", and orders the
/// two as a card would be drawn (CR 614.6, 616.1); the one used up is there again after the undo.
const NEXT: &str = r#"scenario next-draw-undone
cites 614.6
source cr-rule 614.6
seats 4
format commander
tag replacement draw oracle multiplayer
def "Card A" oracle f1fad5ab-d087-4912-b1b9-42733fa34707
def "Card C" oracle c81ca8ff-92f3-481e-82f7-0673b6c74ea0

[setup]
card p1 battlefield "Card A" as @a
card p1 hand "Card C" as @one
mana p1 {U}{6}
card p1 library "Filler Card" x 9
card p2 library "Filler Card" x 9
card p3 library "Filler Card" x 9
card p4 library "Filler Card" x 9
turn p1 main1
priority p1

[actions]
p1 activate @a ability 0
p1 pass
p2 pass
p3 pass
p4 pass
p1 activate @a ability 0
p1 pass
p2 pass
p3 pass
p4 pass
p1 cast @one
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose 0

[expect]
life p1 45
count p1 hand 0
"#;

#[test]
fn the_next_draw_is_undone_and_forked() {
    undone_and_forked(NEXT, 1);
}
