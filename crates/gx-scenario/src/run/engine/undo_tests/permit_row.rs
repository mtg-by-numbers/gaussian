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
