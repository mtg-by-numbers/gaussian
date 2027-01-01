//! Undo, fork, save and load around what is noted on an object for the turn: that it became tapped, and that
//! it can't be regenerated (`marks::link::DONE_THIS_TURN`; CR 603.2, 701.26a, 701.19c).

use super::undone_and_forked;

/// A creature untaps the first time it is tapped and stays tapped the second time: a load that lost
/// the mark, or an undo that kept it, would show it the other way round.
const GAME: &str = r#"scenario first-tap-of-the-turn-undone
cites 701.26a
source cr-rule 701.26a
seats 4
format commander
def "Card A" oracle 67aa946d-e694-494e-ba0c-44880d5bc03e
def "Card B" oracle 546f037b-aea8-4c7a-9b66-373f1be0bac6
def "Bear" oracle 0994d596-0b15-4156-8e94-5b566dcad6cd

[setup]
card p1 battlefield "Card A" as @hero
card p1 battlefield "Card B" as @t1
card p1 battlefield "Card B" as @t2
card p1 battlefield "Bear" as @a
mana p1 {W}{W}
card p1 library "Filler Card" x 9
card p2 library "Filler Card" x 9
card p3 library "Filler Card" x 9
card p4 library "Filler Card" x 9
turn p1 main1
priority p1

[actions]
p1 activate @t1 target @a
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 activate @t2 target @a
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
untapped @t1
untapped @t2
tapped @a
"#;

/// Every step but the first, with the passes that would let a wrong second trigger untap it.
#[test]
fn the_first_tap_of_a_permanent_is_undone_forked_and_saved() {
    undone_and_forked(GAME, 25);
}

/// A creature with a shield is named and destroyed. A load that lost the mark, or an undo that kept it,
/// would regenerate the one or destroy the other.
const BAN: &str = r#"scenario ban-on-regenerating-undone
cites 701.19c
source cr-rule 701.19c
seats 4
format commander
def "Ember" oracle cc87a268-253b-4377-bdc5-474940de8878
def "Bear" oracle 0994d596-0b15-4156-8e94-5b566dcad6cd

[setup]
card p1 battlefield "Ember" as @src
card p2 battlefield "Bear" as @named
card p2 battlefield "Bear" as @other
regen @named
regen @other
mana p1 {R}
card p1 library "Filler Card" x 9
card p2 library "Filler Card" x 9
card p3 library "Filler Card" x 9
card p4 library "Filler Card" x 9
turn p1 main1
priority p1

[actions]
p1 activate @src target @named
p1 pass
p2 pass
p3 pass
p4 pass
p3 op DESTROY @named
p3 op DESTROY @other

[expect]
zone @named graveyard
zone @other battlefield
"#;

#[test]
fn a_ban_on_regenerating_is_undone_forked_and_saved() {
    undone_and_forked(BAN, 6);
}

/// The first counters of the turn on each permanent (CR 603.2, 122.6) are noted beside those marks.
#[test]
fn the_first_counters_on_a_permanent_are_undone_forked_and_saved() {
    let board = |name: &str| super::each_action_undone_and_forked(&format!("603/{name}"));
    board("a-real-creature-that-was-exiled-and-returned-gets-its-first-counter-again");
}
