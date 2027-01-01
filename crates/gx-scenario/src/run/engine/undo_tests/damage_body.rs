//! Undo, fork, save and load between two questions of one combat damage event, when what a
//! permanent does in place of the first damage is staged already (CR 510.2, 614.6, 615.5, 616.1).

use super::{each_action_undone_and_forked, undone_and_forked};

/// Two blocked attackers of p1: one has the damage prevented, loses that many counters and makes
/// that many tokens, one gets counters instead. All damage is doubled, so p1 orders each.
const GAME: &str = r#"scenario what-replaces-damage-undone
cites 614.6 615.5
source cr-rule 614.6
seats 4
format commander
tag replace damage counters token combat oracle multiplayer
def "Card A" oracle 1b92501c-80fe-4ae7-834e-72f57ba41a6a
def "Card B" oracle 4f5a7b65-b7f4-4bad-acfd-35edfb8f86a7
def "Card C" oracle 3d960d33-623a-4415-ae00-f8cffbc15f5a
def "Card D" oracle c0ce54a1-14a1-45f3-91d0-c57b581afc63

[setup]
card p1 battlefield "Card A" as @spirit counter +1/+1 8
card p1 battlefield "Card B" as @plant
card p2 battlefield "Card C"
card p2 battlefield "Card D" as @a
card p2 battlefield "Card D" as @b
card p1 library "Filler Card" x 9
card p2 library "Filler Card" x 9
card p3 library "Filler Card" x 9
card p4 library "Filler Card" x 9
turn p1 begin-combat

[actions]
p1 pass
p2 pass
p3 pass
p4 pass
p1 attack @spirit p2
p1 attack @plant p2
p1 pass
p2 pass
p3 pass
p4 pass
p2 block @a @spirit
p2 block @b @plant
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose 0
p1 choose 2

[expect]
counter @spirit +1/+1 3
damage @spirit 0
count p1 battlefield 7
counter @plant +1/+1 10
damage @plant 0
"#;

#[test]
fn an_order_with_what_replaces_damage_is_undone_and_forked() {
    undone_and_forked(GAME, 2);
}

/// Damage that becomes N, or is only for so much of it, shuffles in, heals or trades counters
/// (CR 614.1a, 615.5, 616.1). The games are the scenario files'.
#[test]
fn what_damage_becomes_is_undone_saved_and_loaded() {
    for name in [
        "616/a-real-ruling-makes-four-or-more-damage-three-before-or-after-a-doubling",
        "616/a-real-giant-prevents-small-damage-unless-it-is-doubled-first",
        "614/a-real-instant-makes-every-damage-of-the-turn-two",
        "614/a-real-mutant-heals-what-it-was-dealt-before-as-it-is-dealt-damage",
        "615/a-real-hydra-trades-a-counter-for-each-damage-while-it-has-one",
        "701/a-real-angel-shuffles-the-creature-it-fights-into-its-owners-library",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// A draw its player may replace, asked before the card moves (CR 614.11).
#[test]
fn a_draw_you_may_replace_is_undone_saved_and_loaded() {
    for name in [
        "614/a-real-lizards-player-skips-a-draw-only-by-choice",
        "614/a-real-enchantment-takes-a-counter-in-place-of-a-draw-by-choice",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// A second draw of the turn that can't happen, and one that may again (CR 121.2b).
#[test]
fn a_limit_of_one_draw_a_turn_is_undone_saved_and_loaded() {
    for name in [
        "121/a-real-spirit-lets-every-player-draw-one-card-in-each-turn",
        "121/a-real-offer-of-more-draws-than-the-turn-allows-is-not-made",
        "121/a-real-number-of-draws-stops-at-what-each-player-may-draw",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// Texts after damage of a mana ability run in the middle of a payment (CR 605.3b, 615.5).
#[test]
fn texts_in_a_payment_are_undone_forked_and_saved() {
    for board in [
        "605/a-real-text-after-prevented-damage-exiles-cards-while-a-spell-is-paid-for",
        "605/a-real-ability-of-damage-prevented-while-a-spell-is-paid-for-waits-for-the-cast",
    ] {
        each_action_undone_and_forked(board);
    }
}
