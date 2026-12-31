//! Undo, save and load over a permission to play a card that is a row of the program
//! (`gx-core::control::cast::origin::permit`; CR 611.2a), as its last turn begins.

use super::*;

/// The top card of player 1's library is exiled; they may play it during their next turn.
const GAME: &str = "scenario saved-while-a-permission-waits
cites 611.2a
source cr-rule 611.2a
seats 4
format commander
def \"Stand-in Glimpse\" oracle 973c684c-a396-4e40-8aaa-365bc64a6f9a
def \"Quick Thought\" oracle c81ca8ff-92f3-481e-82f7-0673b6c74ea0
def \"Tide Flat\" oracle b2c6aa39-2d2a-459c-a555-fb48ba993373

[setup]
card p1 hand \"Stand-in Glimpse\" as @spell
card p1 battlefield \"Tide Flat\" as @island
card p1 library \"Quick Thought\" as @instant
card p1 library \"Filler Card\" x 8
card p2 library \"Filler Card\" x 8
card p3 library \"Filler Card\" x 8
card p4 library \"Filler Card\" x 8
mana p1 {R}{R}{2}{2}{2}
turn p1 main1
priority p1

[actions]
p1 cast @spell
p1 pass-to p1 empty
p1 pass-to p4 upkeep
p1 pass-to p1 upkeep

[expect]
castable-impulse @instant
";

#[test]
fn the_begin_of_its_last_turn_is_undone_saved_and_played_again() {
    let sc = dsl::parse(GAME).expect("the scenario parses");
    let Some((mut e, acts, wants)) = game(&sc) else {
        return;
    };
    let (last, first) = acts.split_last().expect("actions");
    for a in first {
        e.apply(a).expect("an action");
    }
    let open = |e: &mut CoreEngine| matches!(e.observe(wants[0]), Observed::Holds);
    assert!(!open(&mut e), "not before that turn");
    let before = save(&mut e);
    let g = four(&mut e);
    let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
    e.apply(last).expect("the turn begins");
    assert!(open(&mut e), "in that turn");
    let after = save(&mut e);
    let g = four(&mut e);
    rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
        .expect("rollback");
    assert_eq!(differences(&before, &save(&mut e)), "", "the undo");
    load(&mut e, &before);
    assert!(!open(&mut e), "nor in the loaded game");
    e.apply(last).expect("the turn begins");
    assert!(open(&mut e), "in the loaded game's turn");
    assert_eq!(differences(&after, &save(&mut e)), "", "the same end");
}

/// CR 601.3, 611.2a: a permission for one of the cards exiled with an object is used up by the play, comes back
/// with an undo and is as it was in a loaded game; also when the object is gone, and for each card of a turn.
#[test]
fn a_permission_for_one_exiled_card_is_undone_saved_and_loaded() {
    for name in [
        "607/a-real-attacker-of-two-combats-lets-two-of-its-cards-be-cast",
        "607/a-real-attacker-that-died-still-lets-one-card-it-exiled-be-played",
        "607/a-real-land-exiled-with-an-attacker-is-its-one-card-and-the-land-of-the-turn",
        "607/a-real-saga-lets-each-card-it-exiled-be-cast-with-any-mana",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// What ends a permission in the course of a turn, or opens it: the next card its source exiles, an
/// upkeep, the end of combat, an attack, the loss of the creature that exiled it, the play of another of
/// its cards, and a spell cast by its own (CR 611.2a, 611.2b, 607.2a, 601.3).
#[test]
fn a_permission_that_a_turn_or_a_play_ends_is_undone_and_forked() {
    for name in [
        "503/a-real-permission-until-your-next-upkeep-ends-as-that-upkeep-begins",
        "607/a-real-permission-until-another-card-is-exiled-ends-with-the-next-one-of-its-own-source",
        "511/a-real-permission-until-end-of-combat-on-your-next-turn-ends-with-that-combat",
        "508/a-real-permission-in-turns-its-exiler-attacked-is-for-that-creature-alone",
        "508/a-real-permission-in-turns-its-exiler-attacked-holds-while-that-is-a-copy",
        "611/a-real-permission-for-one-of-two-exiled-cards-is-used-up-by-either",
        "611/a-real-permission-while-you-control-its-exiler-is-over-for-good-once-you-do-not",
        "611/a-real-permission-while-you-control-its-exiler-never-begins-once-you-lost-it",
        "614/a-real-creature-cast-from-a-graveyard-by-its-own-permission-enters-with-a-counter",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// The one use each turn of a graveyard permission, spent by a land or by a spell, and which of two is
/// spent (CR 601.1a, 601.3, 611.3d).
#[test]
fn the_one_use_of_a_graveyard_permission_is_undone_and_forked() {
    for name in [
        "611/a-real-permission-for-creature-cards-put-into-the-graveyard-this-turn-but-not-from-the-battlefield",
        "601/a-real-permission-for-a-milled-card-is-one-use-for-a-land-or-a-spell",
        "601/a-real-permission-for-a-milled-card-spent-on-a-spell-plays-no-land",
        "601/a-real-player-uses-up-the-land-of-the-other-permission-and-keeps-that-for-milled-cards",
        "601/a-real-permission-to-cast-one-milled-spell-is-not-for-a-card-surveil-put-there",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// A graveyard permission from a death is only for the player it names; each of its boards is undone,
/// forked, saved and loaded at every action (CR 109.5, 400.3, 716.3).
#[test]
fn a_graveyard_permission_after_a_death_is_undone_and_forked() {
    for name in [
        "716/a-real-adventure-trigger-controller-cannot-cast-in-anothers-graveyard",
        "716/a-real-adventure-detective-in-anothers-graveyard-is-not-castable",
        "716/a-real-adventure-knight-in-anothers-graveyard-is-not-castable",
        "716/a-real-adventure-permission-works-for-both-cards-under-their-owner",
        "716/a-real-adventure-permission-returns-when-control-returns-before-the-death",
        "716/a-real-adventure-token-copy-is-not-a-card-in-the-graveyard",
        "716/a-real-adventure-commander-in-anothers-graveyard-is-not-castable",
        "716/a-real-two-seats-cast-their-own-adventures-and-not-each-others",
        "716/a-real-adventure-permission-of-a-card-ends-after-the-next-turn",
        "400/a-real-adventure-card-that-left-the-graveyard-has-a-new-object",
        "611/a-real-old-landfall-creature-in-anothers-graveyard-is-not-castable",
        "611/a-real-old-creature-is-cast-from-its-owners-graveyard-only",
        "611/a-real-old-grant-of-instants-casts-only-from-its-controllers-graveyard",
        "702/a-real-old-graveyard-cast-from-blitz-is-for-the-card-owner",
        "702/a-real-old-graveyard-cast-from-disturb-is-for-the-card-owner",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// Exert, event-group, and paid-cost exile permissions plus three-zone same-name search after a
/// hand pick: undone, forked, saved, and loaded at every action.
#[test]
fn exert_event_group_paid_permits_and_three_zone_search_are_undone_and_forked() {
    for name in [
        "406/a-real-exert-attacker-exiles-two-playable-until-end-of-next-turn",
        "406/a-real-creature-lets-you-play-cards-exiled-from-opponents-libraries-with-any-mana",
        "406/a-real-enchantment-manifests-and-lets-you-play-exiled-face-down-permanent-this-turn",
        "701/a-real-sorcery-picks-from-revealed-hand-and-exiles-same-name-across-three-zones",
        "701/a-real-green-veil-blocks-blue-counterspells-but-not-white-ones-and-protects-creatures",
    ] {
        each_action_undone_and_forked(name);
    }
}
