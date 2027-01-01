//! Undo, fork, save and load with a condition and a cost on the different mana values in a graveyard
//! (CR 202.3, 601.2f, 608.2h) and with conditions on the starting life total (CR 103.4, 603.4,
//! 611.3a).

use super::{each_action_of, each_action_undone_and_forked};

/// Half of 40 is reached as 1 damage is dealt: 21 is not at most 20, 20 is.
const HALF: &str = "scenario undo-across-half-the-starting-life
cites 611.3a
source cr-rule 611.3a
seats 4
format commander
def \"Card G\" oracle 0d2dd78c-103c-4286-a3a1-e471dc77ed91
def \"Card S\" oracle 25edeff3-7727-4b80-9459-2bb6b8587fb9
def \"Card K\" oracle 6257c2fd-005f-41e3-8a72-af76df1eb134

[setup]
life p2 21
card p2 battlefield \"Card G\" as @god
card p1 hand \"Card S\" as @bolt
card p1 hand \"Card K\" as @kill
mana p1 {G}{B}{R}
turn p1 main1
priority p1

[actions]
p1 cast @bolt target p2
p1 pass
p2 pass
p3 pass
p4 pass
p1 cast @kill target @god
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
zone @god battlefield
zone @kill graveyard
";

/// The first spell asks for a discard at four values, the second asks nothing at five.
#[test]
fn a_count_of_mana_values_in_a_graveyard_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "608/a-real-spell-asks-for-a-discard-only-below-five-different-mana-values",
    );
}

/// A cost that counts them (CR 601.2f).
#[test]
fn a_cost_that_counts_mana_values_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "601/a-real-spell-costs-two-less-for-each-different-mana-value-among-spells-in-the-graveyard",
    );
}

#[test]
fn half_the_starting_life_is_undone_saved_and_loaded() {
    each_action_of(HALF);
}

#[test]
fn life_over_the_start_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "603/a-real-combat-trigger-asks-for-ten-more-life-than-the-start",
    );
}

/// A card returned from a graveyard enters as a copy, and what is lost or gained is the mana value it had there (CR
/// 608.2h).
#[test]
fn the_mana_value_of_a_returned_card_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "608/a-real-returned-copier-costs-the-mana-value-it-had-in-the-graveyard",
    );
    each_action_undone_and_forked(
        "608/a-real-attacker-that-returns-a-copier-costs-the-mana-value-it-had-in-the-graveyard",
    );
}

/// The uses of an ability are counted in rows that a use frees and writes: taken back, forked, saved and loaded
/// (CR 602.5b), also while a copy that reads the count waits on the stack (CR 707.10), and with five abilities of
/// one object counted at once.
#[test]
fn counted_uses_are_undone_forked_and_saved() {
    each_action_undone_and_forked(
        "707/a-copy-of-a-real-given-ability-reads-an-activation-made-while-it-waits",
    );
    each_action_undone_and_forked(
        "113/five-real-given-abilities-that-count-their-activations-count-apart",
    );
    each_action_undone_and_forked("113/a-real-given-ability-keeps-its-count-when-its-card-leaves");
}
