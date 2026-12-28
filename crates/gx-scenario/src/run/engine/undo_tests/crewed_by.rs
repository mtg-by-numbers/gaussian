//! Undo, fork, save and load between the cost of a crew or saddle ability and what asks who was tapped
//! for it (CR 702.122c, 702.171c; `gx_core::marks::link::{CREWED, SADDLED}`).

use super::*;

#[test]
fn who_crewed_a_permanent_is_undone_saved_and_loaded() {
    for name in [
        "702/a-real-attack-puts-a-counter-only-on-a-creature-that-saddled-this-mount",
        "702/a-real-vehicle-attacks-and-a-creature-of-any-of-its-crews-returns",
        "702/a-real-vehicle-exiles-its-crew-until-the-end-step",
        "702/a-real-creature-that-left-and-came-back-did-not-crew",
        "702/a-real-creature-pays-for-a-combat-only-when-a-vehicle-it-crewed-attacks",
        "702/a-real-copy-is-crewed-then-saddled-and-tells-the-two-apart",
        "702/a-real-mount-is-saddled-then-a-crewed-vehicle-and-tells-the-two-apart",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// Who is tapped is noted only in a game with a card that asks, one row for each pair, and the notes
/// are gone as the next turn begins.
#[test]
fn a_game_with_no_card_that_asks_notes_nothing() {
    let asks = "def \"Stand-in Beaver\" oracle 2a4b42b3-6a95-41e1-9741-b35723d8da73\n";
    for (more, want) in [(asks, 2), ("", 0)] {
        let sc = dsl::parse(&format!(
            "scenario two-creatures-saddle-a-mount
cites 702.171c
source cr-rule 702.171c
seats 4
format commander
def \"Stand-in Horse\" oracle 3b319540-4db1-43d3-8f4d-f5a276ad78e4
def \"Moss Bear\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0
{more}
[setup]
card p1 battlefield \"Stand-in Horse\" as @x tapped
card p1 battlefield \"Moss Bear\" as @a
card p1 battlefield \"Moss Bear\" as @b
card p1 library \"Filler Card\" x 5
card p2 library \"Filler Card\" x 5
card p3 library \"Filler Card\" x 5
card p4 library \"Filler Card\" x 5
turn p1 main1
priority p1

[actions]
p1 activate @x
p1 choose @a
p1 choose @b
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
        assert_eq!(noted(&mut e), want, "one for each creature tapped");
        e.apply(last).expect("the next turn");
        assert_eq!(noted(&mut e), 0, "the turn is over");
    }
}

/// A cost of total power that is neither crew's nor saddle's notes nobody, in a game with a card
/// that asks (CR 702.122b, 702.171c).
#[test]
fn a_cost_that_is_neither_notes_nothing() {
    let sc = dsl::parse(
        "scenario two-creatures-pay-a-cost-of-total-power
cites 702.122b
source cr-rule 702.122b
seats 4
format commander
def \"Stand-in Colossus\" oracle 87aa466e-7985-40ff-bef6-dcae35fe0106
def \"Stand-in Beaver\" oracle 2a4b42b3-6a95-41e1-9741-b35723d8da73
def \"Old Wurm\" oracle 6a462a69-3e42-41de-a3aa-a488d9f38d69

[setup]
card p1 battlefield \"Stand-in Colossus\" as @x
card p1 battlefield \"Old Wurm\" as @a
card p1 battlefield \"Old Wurm\" as @b
card p1 library \"Filler Card\" x 5
card p2 library \"Filler Card\" x 5
card p3 library \"Filler Card\" x 5
card p4 library \"Filler Card\" x 5
turn p1 main1
priority p1

[actions]
p1 activate @x
p1 choose @a
p1 choose @b
",
    )
    .expect("the scenario parses");
    let Some((mut e, acts, ..)) = game(&sc) else {
        return;
    };
    for a in &acts {
        e.apply(a).expect("an action");
    }
    assert_eq!(noted(&mut e), 0, "nobody crewed or saddled");
}

/// How many rows say who crewed or saddled a permanent.
fn noted(e: &mut CoreEngine) -> usize {
    let r = four(e).g.regions();
    use gx_core::marks::link::{CREWED, SADDLED};
    (r.links.iter())
        .filter(|l| matches!(l.link, CREWED | SADDLED) && l.owner != 0)
        .count()
}
