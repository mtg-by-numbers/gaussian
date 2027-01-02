//! Undo, fork, save and load over permanents that enter with counters counted by what is chosen for them, with a
//! number less X, or with the static ability of a chosen word (CR 607.2d, 107.1b, 607.2f). The games are the
//! scenario files'.

use super::{each_action_of, each_action_undone_and_forked};

#[test]
fn chosen_as_they_enter_undone_saved_and_loaded() {
    for name in [
        "607/a-real-plaque-has-a-counter-for-each-creature-of-the-type-chosen-for-it",
        "607/a-real-tree-dies-of-the-counters-that-the-choice-brings",
        "616/a-doubler-of-counters-doubles-those-counted-by-the-real-choice",
        "611/a-real-siege-lets-lands-be-played-from-the-graveyard-by-its-second-word-alone",
        "107/a-real-beast-cast-with-two-enters-tapped-with-the-one-counter-that-is-left",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// A chosen creature kept after it changes control, transforms and chooses a seat, and a source put
/// onto the battlefield transformed with no choice made (CR 607.2d, 701.27i, 712.11a): each action
/// taken back, forked, saved and loaded.
#[test]
fn chosen_kept_and_put_transformed_are_undone_saved_and_loaded() {
    each_action_of(CHOSEN_KEPT);
    each_action_undone_and_forked("712/a-real-source-put-transformed-chooses-no-seat");
}

/// The control exchange, the leaving that transforms the source and the chosen seat, every action
/// without the final loss that ends the game (the scenario files' board plays that out).
const CHOSEN_KEPT: &str = r#"# A creature chosen as the source enters stays the chosen creature after it changes control;
# when it leaves the source transforms and its controller chooses an opponent as it transforms
# (CR 607.2d, 701.27i). A seat that is not the chosen player losing does nothing; the
# chosen player losing makes the controller win the game (CR 607.2d).
scenario a-real-chosen-creature-and-chosen-seat-follow-the-source
cites 607.2d 701.27i
source cr-rule 607.2d
seats 4
format commander
tag oracle multiplayer
def "Stand-in Source" oracle 8f52fc65-a914-421a-9426-21eb520d55d5
def "Stand-in Bear" oracle 0994d596-0b15-4156-8e94-5b566dcad6cd
def "Stand-in Ox" oracle 0c7163e6-f5a1-45a5-88c2-19dd9ef0a587
[setup]
card p2 battlefield "Stand-in Bear" as @bear
card p3 battlefield "Stand-in Bear" as @doomed
card p1 battlefield "Stand-in Ox" as @ox
card p1 hand "Stand-in Source" as @src
card p1 library "Filler Card" x 5
card p2 library "Filler Card" x 5
card p3 library "Filler Card" x 5
card p4 library "Filler Card" x 5
mana p1 {B}{B}{B}{B}{B}
turn p1 main1
priority p1
[actions]
p1 cast @src
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
[expect]
zone @src battlefield
decision p1 choose
[actions]
p1 choose @bear
[expect]
zone @src battlefield
zone @doomed graveyard
power @src 4
power @ox 1
power @bear 2
[actions]
p1 op EXCHANGE_CONTROL @ox @bear
p1 pass-to p1 main1
[expect]
controller @bear p1
controller @ox p2
power @bear 2
power @ox 1
[actions]
p1 op DESTROY @bear
p1 pass
[expect]
zone @bear graveyard
count p1 stack 1
[actions]
p2 pass
p3 pass
p4 pass
[expect]
decision p1 choose
[actions]
p1 choose p2
[expect]
chosen-player @src p2
back-face-up @src
power @src 8
subtype @src Dragon
[actions]
p3 concede
p1 pass
[expect]
lost p3
alive p1
alive p2
alive p4
events GameOver 0
count p1 stack 0
decision p2 priority main1
"#;
