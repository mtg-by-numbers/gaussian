//! Undo, fork, save and load between a block and what asks who fought whom (CR 508.1, 509.1g;
//! `gx_core::marks::link::{BLOCKED_PAIR, COMBAT_PHASES}`).

use super::*;

#[test]
fn who_fought_whom_is_undone_saved_and_loaded() {
    for name in [
        "506/a-real-creature-that-dies-hits-only-what-it-blocked-in-this-combat",
        "506/a-real-creature-that-blocked-this-combat-is-marked-at-its-end-though-it-left-combat",
        "509/a-real-spell-destroys-both-the-blockers-and-the-blocked-of-its-target",
        "509/a-real-enchantment-destroys-all-that-blocked-or-were-blocked-this-turn",
        "702/a-real-enlist-soldier-gives-double-strike-and-draws-in-its-first-combat-only",
        "506/a-real-lich-returns-a-creature-from-main-not-one-put-into-graveyard-this-combat",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// A block is noted only in a game with a card that asks, and the notes are gone as the next turn begins.
#[test]
fn a_combat_in_a_game_with_no_card_that_asks_notes_nothing() {
    let asks = "def \"Stand-in Wall\" oracle 0297eeb2-47ec-4f9a-b1ad-4e7286994f00\n";
    // One attacker's phase, one pair and the blocker's phase.
    for (more, want) in [(asks, 3), ("", 0)] {
        let sc = dsl::parse(&format!(
            "scenario one-creature-blocks-another
cites 509.1g
source cr-rule 509.1g
seats 4
format commander
def \"Moss Bear\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0
{more}
[setup]
card p1 battlefield \"Moss Bear\" as @a
card p2 battlefield \"Moss Bear\" as @b
card p1 library \"Filler Card\" x 5
card p2 library \"Filler Card\" x 5
card p3 library \"Filler Card\" x 5
card p4 library \"Filler Card\" x 5
turn p1 begin-combat
priority p1

[actions]
p1 pass
p2 pass
p3 pass
p4 pass
p1 attack @a p2
p1 pass
p2 pass
p3 pass
p4 pass
p2 block @b @a
p1 pass-to p2 main1
"
        ))
        .expect("the scenario parses");
        let Some((mut e, acts, ..)) = game(&sc) else {
            return;
        };
        let (last, first) = acts.split_last().expect("actions");
        for a in first {
            e.apply(a).expect("an action");
        }
        assert_eq!(noted(&mut e), want, "a pair and two phases");
        e.apply(last).expect("the next turn");
        assert_eq!(noted(&mut e), 0, "the turn is over");
    }
}

/// How many rows say what a creature did in combat.
fn noted(e: &mut CoreEngine) -> usize {
    use gx_core::marks::link::{BLOCKED_PAIR, COMBAT_PHASES, DONE_THIS_TURN};
    let r = four(e).g.regions();
    let ours = |l: u16| {
        (BLOCKED_PAIR.0..=BLOCKED_PAIR.1).contains(&l)
            || matches!(l, COMBAT_PHASES | DONE_THIS_TURN)
    };
    (r.links.iter())
        .filter(|l| ours(l.link) && l.owner != 0)
        .count()
}
