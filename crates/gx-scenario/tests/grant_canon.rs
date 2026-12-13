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
