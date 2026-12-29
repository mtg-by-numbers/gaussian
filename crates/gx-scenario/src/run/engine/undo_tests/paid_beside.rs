//! Undo, save and load while a player pays in a resolution and another player leaves
//! (`gx-core::control::leave::during_payment`; CR 104.3a, 734.1).

use super::*;

/// p1 is asked whether to behold as their permanent enters, and p4 leaves then.
const GAME: &str = "scenario saved-while-a-bystander-of-a-payment-leaves
cites 104.3a
source cr-rule 104.3a
seats 4
format commander
def \"Card S\" oracle 71cb48e2-2328-471c-a04a-7b6461f378f4
def \"Card W\" oracle 7422f43d-0c1e-42cb-864d-1c63f2ec533a

[setup]
card p1 hand \"Card S\" as @s
card p1 hand \"Card W\" as @h
card p1 battlefield \"Card W\" as @w
card p4 battlefield \"Card W\" as @x
card p1 library \"Card W\" x 5
card p2 library \"Card W\" x 5
card p3 library \"Card W\" x 5
card p4 library \"Card W\" x 5
mana p1 {R}{R}
turn p1 main1
priority p1

[actions]
p1 cast @s
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p4 concede
";

/// The departure alone is taken back once, inside the open payment.
#[test]
fn leaving_beside_a_payment_is_undone_and_forked() {
    let rest = "\n[expect]\nlost p4\ncount p4 battlefield 0\ndecision p1 choose\n";
    undone_and_forked(&format!("{GAME}{rest}"), 1);
}

/// p1 has picked p4's land for a payment of two when p4 leaves.
const PICKED: &str = "scenario saved-while-a-picked-permanent-leaves
cites 118.3
source cr-rule 118.3
seats 4
format commander
def \"Card D\" oracle 7ce9513e-50f3-4d36-889b-b180a8a16252
def \"Black Fen\" oracle 56719f6a-1a6c-4c0a-8d21-18f7d7350b68

[setup]
card p1 hand \"Card D\" as @a
card p1 battlefield \"Black Fen\" as @s1
card p1 battlefield \"Black Fen\" as @s2
card p4 battlefield \"Black Fen\" as @g controller p1
card p1 library \"Black Fen\" x 5
card p2 library \"Black Fen\" x 5
card p3 library \"Black Fen\" x 5
card p4 library \"Black Fen\" x 5
mana p1 {B}{B}{C}{C}{C}{C}{C}
turn p1 main1
priority p1

[actions]
p1 cast @a
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose yes
p1 choose @g
p4 concede
";

/// Plays the game to its end and undoes all of it: the player who left is back.
fn undone_whole(rest: &str) {
    undone_game(&format!("{GAME}{rest}"));
}

/// [`undone_whole`] of any game.
pub(super) fn undone_game(text: &str) {
    let sc = dsl::parse(text).expect("the scenario parses");
    let Some((mut e, acts, wants)) = game(&sc) else {
        return;
    };
    let g = four(&mut e);
    let before = held(&mut g.g);
    let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
    for a in &acts {
        e.apply(a).expect("an action");
    }
    for x in wants {
        assert!(matches!(e.observe(x), Observed::Holds), "{x:?}");
    }
    let g = four(&mut e);
    rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
        .expect("rollback");
    assert!(held(&mut g.g) == before, "the store after the undo");
}

#[test]
fn a_payment_that_is_made_is_undone_with_the_departure_beside_it() {
    undone_whole(
        "p1 choose @w\n\n[expect]\nlost p4\ncount p4 battlefield 0\ntokens p1 1\nstack 0\n",
    );
}

#[test]
fn a_payment_that_goes_back_is_undone_with_the_departure_beside_it() {
    undone_whole(
        "p1 choose done\n\n[expect]\nlost p4\ncount p4 battlefield 0\ntokens p1 0\nstack 0\n",
    );
}

/// The list that is closed with what was picked in it is open again after the undo.
#[test]
fn a_pick_that_leaves_with_its_owner_is_undone_and_forked() {
    undone_and_forked(
        &format!("{PICKED}\n[expect]\nlost p4\ndecision p1 choose\n"),
        1,
    );
}

#[test]
fn a_payment_picked_again_after_a_departure_is_undone() {
    undone_game(&format!(
        "{PICKED}p1 choose @s1\np1 choose @s2\n\n[expect]\nlost p4\nzone @s1 graveyard\nzone @a battlefield\n"
    ));
}
