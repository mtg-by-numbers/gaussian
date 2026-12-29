//! Undo, save and load while a player says what each entering creature attacks
//! (`gx-core::control::replace::entry::attacks`; CR 508.4).

use super::*;

/// Two tokens enter at one time in p1's combat: one question each, both in the batch that waits.
const GAME: &str = "scenario saved-while-entering-attackers-are-asked-for
cites 508.4
source cr-rule 508.4
seats 4
format commander
def \"Card K\" oracle ff9f5bbb-43c4-481e-9bd7-db9f246355ae
def \"Card B\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0
def \"Card S\" oracle 5b2364d7-a811-4595-a1b4-224c70555ffa
def \"Card L\" oracle bc71ebf6-2056-41f7-be35-b2e5c34afa99

[setup]
card p1 battlefield \"Card K\" as @k
card p1 battlefield \"Card B\" as @a
card p1 hand \"Card S\" as @s
card p1 battlefield \"Card L\" x 2
autopay
turn p1 begin-combat number 3
priority p1

[actions]
p1 pass
p2 pass
p3 pass
p4 pass
p1 attack @a p2
p1 cast @s
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose p3
p1 choose p4

[expect]
tokens p1 2 creature
";

#[test]
fn what_entering_creatures_attack_is_undone_saved_and_loaded() {
    undone_and_forked(GAME, 2);
}

/// The same game, but a defender leaves while the second token is asked for.
#[test]
fn a_defender_who_leaves_at_the_question_is_undone_saved_and_loaded() {
    let at = GAME.find("p1 choose p4").expect("the last answer");
    let text = format!(
        "{}p4 concede\np1 choose p2\n\n[expect]\ntokens p1 2 creature\n",
        &GAME[..at]
    );
    undone_and_forked(&text, 2);
}

/// The same game, but the player who is asked leaves.
#[test]
fn leaving_at_the_question_is_undone_saved_and_loaded() {
    let at = GAME.find("p1 choose p4").expect("the last answer");
    let text = format!("{}p1 concede\n", &GAME[..at]);
    undone_and_forked(&text, 1);
}

/// The two questions are about two tokens, and each says which one (`gx-core::control::choose::placed`).
#[test]
fn each_question_names_the_creature_that_enters() {
    use gx_core::control::choose::placed;
    let sc = dsl::parse(GAME).expect("the scenario parses");
    let Some((mut e, acts, _)) = game(&sc) else {
        return;
    };
    let (last, before) = acts.split_last().expect("actions");
    let (first, before) = before.split_last().expect("actions");
    for a in before {
        e.apply(a).expect("an action");
    }
    let mut asked = |a: &dsl::Action| {
        let g = four(&mut e);
        let top = g.g.control.top;
        let x = placed(&mut *g.g, top).expect("a question about what enters");
        e.apply(a).expect("the answer");
        x
    };
    let (one, two) = (asked(first), asked(last));
    assert_ne!(one.object, two.object);
    assert!(
        one.token.is_some() && one.token == two.token,
        "{one:?} {two:?}"
    );
    let g = four(&mut e);
    let top = g.g.control.top;
    assert_eq!(placed(&mut *g.g, top), None);
}
