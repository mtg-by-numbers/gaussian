//! The "activate only once" mark of a granted ability (CR 602.5c) survives a canonical export and
//! import, and two stores that differ only in raw timestamps (CR 613.7) export one blob. Stand-in
//! cards by Oracle id, so it needs the pinned release (`.cards/oracle-grammar`).

gx_alloc::install!();

use gx_scenario::dsl::{self, Step};
use gx_scenario::run::{CoreEngine, Engine, Observed};

/// A creature given two "{0}: untap this creature, activate only once" abilities by two instants.
const BOARD: &str = "scenario t\ncites 602.5c\nsource cr-rule 602.5c\nseats 2\nformat duel\n\
def \"Ash Bear\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0\n\
def \"Vigor Touch\" oracle 84f1e596-f56f-48c9-9bff-2c0bb2cea2d3\n\
[setup]\ncard p1 battlefield \"Ash Bear\" as @bear\ncard p1 hand \"Vigor Touch\" as @a\n\
card p1 hand \"Vigor Touch\" as @b\nmana p1 {G}{G}{G}{G}{G}{G}\n\
card p1 library \"Filler Card\" x 5\ncard p2 library \"Filler Card\" x 5\nturn p1 main1\npriority p1\n\
[actions]\np1 cast @a target @bear\np1 pass\np2 pass\np1 cast @b target @bear\np1 pass\np2 pass\n\
p1 activate @bear ability 0\np1 pass\np2 pass\n\
[expect]\nnot-offered activate @bear 0\noffered activate @bear 1\n\
[actions]\np1 activate @bear ability 1\np1 pass\np2 pass\n\
[expect]\nnot-offered activate @bear 0\nnot-offered activate @bear 1\n";

/// What `after` does to the engine once `cut` actions have run; the rest of the steps then run.
fn play(cut: usize, after: impl FnOnce(&mut CoreEngine)) {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("grant_canon: no .cards/oracle-grammar; skipped");
        return;
    }
    let sc = dsl::parse(BOARD).expect("parses");
    let mut eng = CoreEngine::new();
    eng.setup(&sc).expect("sets up");
    let (mut acts, mut after) = (0, Some(after));
    for step in &sc.steps {
        match &step.item {
            Step::Act(a) => {
                eng.apply(a).expect("applies");
                acts += 1;
                if acts == cut {
                    after.take().expect("once")(&mut eng);
                }
            }
            Step::Expect(e) => assert_eq!(eng.observe(e), Observed::Holds, "{e:?}"),
            Step::Tape(_) => {}
        }
    }
}

/// Exports canonically and imports back, as the rest of the steps then expect.
fn trip(eng: &mut CoreEngine) {
    eng.canon_round_trip().expect("a game").expect("round trips");
}

#[test]
fn a_spent_grant_and_a_fresh_one_keep_their_use_through_an_export_and_import() {
    play(9, trip);
}

#[test]
fn two_spent_grants_stay_spent_through_an_export_and_import() {
    play(12, trip);
}

#[test]
fn stores_that_differ_only_in_raw_timestamps_export_one_blob() {
    // Past 8192, so the timestamp bits of a mark wrap.
    for by in [1, 0x2345, 0x12345] {
        play(9, |eng| {
            let before = eng.canon_export().expect("a game").expect("exports");
            eng.restamp(by);
            let after = eng.canon_export().expect("a game").expect("exports");
            assert!(before == after, "restamped by {by:#x}: other canonical bytes");
            trip(eng);
        });
    }
}

/// A creature granted a once-each-turn tap trigger by one giver, used, then the
/// giver leaves and returns as a new object (CR 113.2c, 602.5c, 400.7, 613.7).
const TRIG_BOARD: &str = "scenario t\ncites 113.2c 400.7\nsource cr-rule 113.2c\nseats 4\nformat commander\n\
def \"Card G\" oracle d5e5cf55-eb9e-4f01-9056-791215411b27\n\
def \"Card E\" oracle 68954295-54e3-4303-a6bc-fc4547a4e3a3\n\
def \"Card B\" oracle 0fd57894-b917-41c8-a394-360d1d31b236\n\
[setup]\ncard p1 battlefield \"Card G\" as @g\ncard p1 battlefield \"Card E\" as @e\n\
card p1 hand \"Card B\" as @b\nmana p1 {W}\n\
card p1 library \"Filler Card\" x 5\ncard p2 library \"Filler Card\" x 5\n\
card p3 library \"Filler Card\" x 5\ncard p4 library \"Filler Card\" x 5\n\
turn p1 main1\npriority p1\n\
[actions]\np1 op TAP @e\np1 pass\np2 pass\np3 pass\np4 pass\n\
[expect]\nevents TriggerPend 1\nuntapped @e\n\
[actions]\np1 op TAP @e\n\
[expect]\nevents TriggerPend 1\ntapped @e\n\
[actions]\np1 cast @b target @g\np1 pass\np2 pass\np3 pass\np4 pass\n\
p1 op UNTAP @e\np1 op TAP @e\np1 pass\np2 pass\np3 pass\np4 pass\n\
[expect]\nevents TriggerPend 2\nuntapped @e\n\
[actions]\np1 op TAP @e\n\
[expect]\nevents TriggerPend 2\ntapped @e\n";

fn play_board(board: &str, cut: usize, after: impl FnOnce(&mut CoreEngine)) {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("grant_canon: no .cards/oracle-grammar; skipped");
        return;
    }
    let sc = dsl::parse(board).expect("parses");
    let mut eng = CoreEngine::new();
    eng.setup(&sc).expect("sets up");
    let (mut acts, mut after) = (0, Some(after));
    for step in &sc.steps {
        match &step.item {
            Step::Act(a) => {
                eng.apply(a).expect("applies");
                acts += 1;
                if acts == cut {
                    after.take().expect("once")(&mut eng);
                }
            }
            Step::Expect(e) => assert_eq!(eng.observe(e), Observed::Holds, "{e:?}"),
            Step::Tape(_) => {}
        }
    }
}

#[test]
fn a_granted_once_each_turn_trigger_mark_survives_export_and_restamp() {
    // Cut 5: after first giver's trigger resolved (still spent while @g stays).
    play_board(TRIG_BOARD, 5, trip);
    for by in [1, 0x2345, 0x12345] {
        play_board(TRIG_BOARD, 5, |eng| {
            let before = eng.canon_export().expect("a game").expect("exports");
            eng.restamp(by);
            let after = eng.canon_export().expect("a game").expect("exports");
            assert!(
                before == after,
                "restamped by {by:#x}: other canonical bytes"
            );
            trip(eng);
        });
    }
    // Cut 11: after @g left and returned as a new object (stale mark cleared to 0; @g fresh).
    play_board(TRIG_BOARD, 11, trip);
}

/// A delayed trigger that will make a copy of a sacrificed token keeps the token as it last existed
/// (CR 603.7c, 608.2h; #7740).
const GONE_BOARD: &str = "scenario t\ncites 608.2h\nsource cr-rule 608.2h\nseats 2\nformat duel\n\
def \"Copier\" oracle 0752fe67-9b8a-42c0-90e3-087d426b2f3b\n\
def \"Gray Golem\" oracle 24e48968-bfeb-4965-9e06-8b04397fcb53\n\
def \"Eater\" oracle 06a94ea3-6cda-42fe-ba3b-40a0e9044f8e\n\
[setup]\ncard p1 battlefield \"Copier\" as @copier\ncard p1 battlefield \"Gray Golem\" as @golem token\n\
card p1 battlefield \"Eater\" as @eater\nmana p1 {2}\nawait @tok \"Gray Golem\"\n\
card p1 library \"Filler Card\" x 5\ncard p2 library \"Filler Card\" x 5\nturn p1 main2\npriority p1\n\
[actions]\np1 activate @eater\np1 choose @golem\np1 pass\np2 pass\np1 choose yes\n\
p1 pass\np2 pass\np1 pass\np2 pass\np1 pass\np2 pass\n\
[expect]\ntokens p1 1 creature\nstats @tok 6 2\n";

#[test]
fn a_delayed_copy_of_an_object_that_is_gone_survives_an_export_and_import() {
    // Cut 5: the delayed trigger waits. Cut 9: it is on the stack.
    play_board(GONE_BOARD, 5, trip);
    play_board(GONE_BOARD, 9, trip);
}
