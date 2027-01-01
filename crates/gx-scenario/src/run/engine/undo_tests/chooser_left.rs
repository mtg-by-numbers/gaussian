//! Undo, save and load while a cast asks an opponent for its target and that opponent leaves
//! (`gx-core::control::leave::withdraw::passes_on`; CR 104.3a, 734.1, 800.4g).

use super::*;

/// An opponent chooses the spell's target. p1 names p2, then p3; only those two have a creature.
const GAME: &str = "scenario saved-while-the-opponent-who-chooses-leaves
cites 800.4g
source cr-rule 800.4g
seats 4
format commander
def \"Card E\" oracle 23a60803-6b0f-48ee-aa3b-12a3c5fc62cf
def \"Card B\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0

[setup]
card p1 hand \"Card E\" as @x
mana p1 {W}{4}
autopay
card p2 battlefield \"Card B\" as @a
card p3 battlefield \"Card B\" as @d
card p1 library \"Card B\" x 12
card p2 library \"Card B\" x 12
card p3 library \"Card B\" x 12
card p4 library \"Card B\" x 12
turn p1 main1
priority p1

[actions]
p1 cast @x
p1 choose p2
p2 concede
";

/// The departure and the new name are each taken back once, inside the open cast.
#[test]
fn leaving_at_the_choice_of_a_target_is_undone_and_forked() {
    let rest = "p1 choose p3\n\n[expect]\ndecision p3 choose\nstack 1\n";
    undone_and_forked(&format!("{GAME}{rest}"), 2);
}

/// The second departure takes the whole cast back: undone, the first leaver is still gone and the cast is open.
#[test]
fn a_cast_that_goes_back_with_the_second_leaver_is_undone_and_forked() {
    let rest = "p1 choose p3\np3 concede\n\n[expect]\ndecision p1 priority\nstack 0\nzone @x hand\ncount p2 battlefield 0\n";
    undone_and_forked(&format!("{GAME}{rest}"), 3);
}

/// Undone from after the cast to before it, the player who left in it is back.
#[test]
fn the_whole_cast_is_undone_with_the_departure_in_it() {
    let rest = "p1 choose p3\np3 choose @d\n\n[expect]\ndecision p1 priority\nstack 1\n";
    let sc = dsl::parse(&format!("{GAME}{rest}")).expect("the scenario parses");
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
