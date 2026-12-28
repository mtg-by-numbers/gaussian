//! Undo, fork, save and load while what a put says of a permanent waits for the copy question (CR 614.12,
//! 616.1c), as a creature enters with a keyword (CR 614.1c), and while a doubled choice of counters is open (CR
//! 614.12a).

use super::undone_and_forked;

/// The gate is in the frame of the question: a game that lost it would give the counter to a permanent
/// that is no creature, or none to one that is.
const COPY: &str = r#"scenario enters-when-undone
cites 616.1c
source cr-rule 616.1c
seats 4
format commander
def "Stand-in Rescue" oracle e43e8c00-f1e7-49d2-bb27-f1c16d85cc22
def "Relic" oracle 02e81bb8-ba80-4483-9b9f-973dcae0fc9d
def "Stand-in Mimic" oracle 6c85271c-c711-49b0-a72e-9e576c33714d

[setup]
card p1 battlefield "Relic" as @relic
card p1 graveyard "Stand-in Mimic" as @mimic
card p1 hand "Stand-in Rescue" as @a
mana p1 {W}{1}
card p1 library "Filler Card" x 9
card p2 library "Filler Card" x 9
card p3 library "Filler Card" x 9
card p4 library "Filler Card" x 9
turn p1 main1
priority p1

[actions]
p1 cast @a target @mimic
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose @relic

[expect]
zone @mimic battlefield
counter @mimic +1/+1 0
"#;

/// The keyword is a mark of the permanent: undone with the entry, and saved with it.
const KICKED: &str = r#"scenario kicked-keyword-undone
cites 614.1c
source cr-rule 614.1c
seats 4
format commander
def "Sprite" oracle 109f7a7d-dc08-4c8f-8065-93c620a9194e

[setup]
card p1 hand "Sprite" as @k
mana p1 {U}{U}{3}
card p1 library "Filler Card" x 9
card p2 library "Filler Card" x 9
card p3 library "Filler Card" x 9
card p4 library "Filler Card" x 9
turn p1 main1
priority p1

[actions]
p1 cast @k kick 1
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
has-keyword @k flying
counter @k +1/+1 2
"#;

/// The question of the kind of counter is in the frame with the doubler that waits behind it.
const CHOICE: &str = r#"scenario counter-choice-undone
cites 614.12a
source cr-rule 614.12a
seats 4
format commander
def "Doubler" oracle 28fe909b-06e0-424c-9f75-c824a25f5865
def "Tribune" oracle ba477a45-84cc-4a85-98e4-50dca3e58788

[setup]
card p1 battlefield "Doubler" as @double
card p1 hand "Tribune" as @one
mana p1 {W}{U}{2}
card p1 library "Filler Card" x 9
card p2 library "Filler Card" x 9
card p3 library "Filler Card" x 9
card p4 library "Filler Card" x 9
turn p1 main1
priority p1

[actions]
p1 cast @one
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose 0

[expect]
counter @one +1/+1 2
counter @one first-strike 0
counter @one vigilance 0
"#;

/// The copy is settled when the player it enters under is asked, with an effect on it behind both.
const UNDER: &str = r#"scenario entry-under-an-opponent-undone
cites 616.1b
source cr-rule 616.1b
seats 4
format commander
def "Sleeper" oracle 0f0f3712-8d13-41a5-b332-2ab34e48d79d
def "Clone" oracle 42226b87-0746-4ebf-9fd0-108d508462af
def "Noble" oracle 4bba3663-7f3c-4589-88aa-cf0bfe36b171

[setup]
card p1 battlefield "Noble" as @n
card p2 battlefield "Sleeper" as @s
card p1 hand "Clone" as @c
mana p1 {U}{3}
card p1 library "Filler Card" x 9
card p2 library "Filler Card" x 9
card p3 library "Filler Card" x 9
card p4 library "Filler Card" x 9
turn p1 main1
priority p1

[actions]
p1 cast @c
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose @s
p1 choose p3

[expect]
controller @c p3
tapped @c
"#;

#[test]
fn a_test_that_waits_for_the_copy_is_undone_forked_and_saved() {
    undone_and_forked(COPY, 2);
}

#[test]
fn a_keyword_it_entered_with_is_undone_forked_and_saved() {
    undone_and_forked(KICKED, 1);
}

#[test]
fn a_choice_of_counters_behind_a_doubler_is_undone_forked_and_saved() {
    undone_and_forked(CHOICE, 2);
}

#[test]
fn a_choice_of_who_it_enters_under_is_undone_forked_and_saved() {
    undone_and_forked(UNDER, 2);
}
