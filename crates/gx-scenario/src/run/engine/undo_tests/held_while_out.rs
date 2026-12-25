//! Undo, save and load over the fact that a phased-out permanent has been back with its owner since
//! their turn began (`gx-core::control::follow::while_out`; CR 302.6, 702.26d).

use super::*;
use gx_state::facts::{self, HELD_WHILE_OUT};

/// Player 2 borrows player 1's creature in player 4's turn. It phases out, the borrowing ends, and
/// player 1's turn begins; it phases in during that turn, and may attack.
const GAME: &str = "scenario saved-while-held-out
cites 302.6
source cr-rule 302.6
seats 4
format commander
def \"Card A\" oracle cc4e8b8e-f615-4842-84c5-d6154986b666
def \"Card S\" oracle 634d6357-af76-4e25-8c63-81522bc726f5

[setup]
card p1 battlefield \"Card A\" as @lent
card p2 hand \"Card S\" as @spell
mana p2 {R}{R}{R}{R}{R}
turn p4 main1
priority p4
card p1 library \"Filler Card\" x 8
card p2 library \"Filler Card\" x 8
card p3 library \"Filler Card\" x 8
card p4 library \"Filler Card\" x 8

[actions]
p4 pass
p1 pass
p2 cast @spell target @lent
p2 pass
p3 pass
p4 pass
p1 pass
p4 op PHASE_OUT @lent
p4 pass-to p1 main1
p1 op PHASE_IN @lent
p1 pass-to p1 begin-combat
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
phased-in @lent
controller @lent p1
decision p1 attackers
offered attack @lent p2
";

/// The action in which player 1's turn begins.
const BEGINS: usize = 8;

/// How many permanents have the fact.
fn marked(e: &mut CoreEngine) -> usize {
    let words = four(e).g.facts.iter();
    words
        .filter(|&&w| facts::get(w, HELD_WHILE_OUT) != 0)
        .count()
}

/// `GAME` played into player 1's turn by an engine with `mutation`; `None` with no card data.
fn at_turn(sc: &dsl::Scenario, mutation: Mutation) -> Option<CoreEngine> {
    let (mut e, acts, _) = game(sc)?;
    e.mutation = mutation;
    for a in &acts[..=BEGINS] {
        e.apply(a).expect("an action");
    }
    e.mutation = Mutation::None;
    Some(e)
}

/// The lines of the facts that do not hold at the end of `GAME`.
fn wrong(e: &mut CoreEngine, sc: &dsl::Scenario) -> Vec<u32> {
    let mut lines = Vec::new();
    for s in &sc.steps {
        if let dsl::Step::Expect(x) = &s.item
            && !matches!(e.observe(x), Observed::Holds)
        {
            lines.push(s.line);
        }
    }
    lines
}

/// The rest of `GAME`, from player 1's turn on.
fn play(e: &mut CoreEngine, sc: &dsl::Scenario) {
    let acts = sc.steps.iter().filter_map(|s| match &s.item {
        dsl::Step::Act(a) => Some(a),
        _ => None,
    });
    for a in acts.skip(BEGINS + 1) {
        e.apply(a).expect("an action");
    }
}

#[test]
fn a_save_made_while_it_is_held_out_plays_to_the_same_end() {
    let sc = dsl::parse(GAME).expect("the scenario parses");
    let Some(mut e) = at_turn(&sc, Mutation::None) else {
        return;
    };
    assert_eq!(marked(&mut e), 1, "the fact is set");
    let saved = save(&mut e);
    play(&mut e, &sc);
    assert_ne!(differences(&saved, &save(&mut e)), "");
    assert!(wrong(&mut e, &sc).is_empty(), "the game played on");
    assert_eq!(marked(&mut e), 0, "the fact is used up");
    let end = save(&mut e);
    load(&mut e, &saved);
    assert_eq!(marked(&mut e), 1, "the save has the fact");
    play(&mut e, &sc);
    assert!(wrong(&mut e, &sc).is_empty(), "the save played on");
    assert_eq!(differences(&end, &save(&mut e)), "", "the same end");
}

/// A save from before the fact was kept loads and plays on as it did then: the creature is new.
#[test]
fn a_save_without_the_fact_plays_on_as_it_did() {
    let sc = dsl::parse(GAME).expect("the scenario parses");
    let old = Mutation::by_name("BackWhileOutIsNew").expect("the older engine");
    let Some(mut e) = at_turn(&sc, old) else {
        return;
    };
    assert_eq!(marked(&mut e), 0);
    let saved = save(&mut e);
    load(&mut e, &saved);
    play(&mut e, &sc);
    let line = |l: &u32| GAME.lines().nth(*l as usize - 1);
    let lines = wrong(&mut e, &sc);
    let lines: Vec<_> = lines.iter().filter_map(line).collect();
    assert_eq!(lines, ["decision p1 attackers", "offered attack @lent p2"]);
}

#[test]
fn undoing_the_turns_begin_takes_the_fact_back() {
    let sc = dsl::parse(GAME).expect("the scenario parses");
    let Some((mut e, acts, _)) = game(&sc) else {
        return;
    };
    for a in &acts[..BEGINS] {
        e.apply(a).expect("an action");
    }
    let before = save(&mut e);
    let g = four(&mut e);
    let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
    e.apply(acts[BEGINS]).expect("the turn begins");
    assert_eq!(marked(&mut e), 1);
    let g = four(&mut e);
    rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
        .expect("rollback");
    assert_eq!(marked(&mut e), 0);
    assert!(save(&mut e) == before, "the store after the undo");
}
