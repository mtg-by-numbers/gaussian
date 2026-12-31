//! Undo, save and load while a player says which effect replaces all the cards of one instruction to draw
//! (`gx-core::replace::whole_draw`; CR 121.2a, 616.1).

use super::*;

/// p2 would draw two cards, and p1 and p3 each have an effect on that. Then the one draw that is left could dredge.
const GAME: &str = "scenario saved-while-a-whole-draw-is-replaced
cites 121.2a
source cr-rule 121.2a
seats 4
format commander
def \"Card A\" oracle 278e51fe-3cd9-4c82-bd81-2164771f8611
def \"Card B\" oracle 8f32ceb2-92c2-4dde-bf73-40bb79c3fcef
def \"Card C\" oracle 9a53ef0d-8e29-4128-9cc4-fbdd3e4fdb84

[setup]
card p1 battlefield \"Card A\" as @a
card p3 battlefield \"Card A\" as @b
card p2 hand \"Card B\" as @w
card p2 graveyard \"Card C\" as @g
mana p2 {3}{U}
card p1 library \"Filler Card\" x 4
card p2 library \"Filler Card\" x 4
card p3 library \"Filler Card\" x 4
card p4 library \"Filler Card\" x 4
turn p1 main1
priority p1

[actions]
p1 pass
p2 cast @w target p2
p2 pass
p3 pass
p4 pass
p1 pass
p2 choose @b
p2 choose 2

[expect]
count p1 hand 0
count p2 hand 1
count p3 hand 1
zone @g hand
zone @w graveyard
";

#[test]
fn a_replaced_whole_draw_is_undone_saved_and_loaded() {
    undone_and_forked(GAME, 2);
}

/// The same game, but the player who is asked leaves.
#[test]
fn leaving_at_a_whole_draw_is_undone_saved_and_loaded() {
    let at = GAME.find("p2 choose @b").expect("the first answer");
    let text = format!("{}p2 concede\n", &GAME[..at]);
    undone_and_forked(&text, 1);
}
