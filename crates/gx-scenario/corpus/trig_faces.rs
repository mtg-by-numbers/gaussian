//! The trigger and face fixes after REVIEW-main-f7b03ba (F2, F4): each
//! scenario runs through `CoreEngine`, whose every engine call is made with
//! the checking allocator armed (an allocation refuses the action), and
//! fails on the mutation that breaks its rule.

gx_alloc::install!();

use gx_scenario::ledger::{self, Pin};
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine, Outcome};
use std::path::PathBuf;

/// The repo root, as the corpus test finds it (runfiles under Bazel).
fn root() -> PathBuf {
    ledger::root().expect("repo root with tools/spike/cr-ids.txt")
}

fn pin() -> Pin {
    let ids = std::fs::read_to_string(root().join("tools/spike/cr-ids.txt"));
    Pin::parse(&ids.unwrap_or_else(|e| panic!("cr-ids: {e}")))
}

fn outcome(file: &str, m: Mutation) -> Outcome {
    let root = root();
    let r = run::run_file(
        &root,
        &root.join("scenarios").join(file),
        &pin(),
        &mut CoreEngine::mutant(m),
    );
    r.outcome
}

fn passes_and_fails_on(file: &str, m: Mutation) {
    let good = outcome(file, Mutation::None);
    assert_eq!(good, Outcome::Pass, "{file}: {good:?}");
    let bad = outcome(file, m);
    assert!(matches!(bad, Outcome::Fail(_)), "{file} on {m:?}: {bad:?}");
}

/// F2: a cast trigger fires at 601.2i (`CastCommitted`), not at the
/// proposal; a spell copy (707.10) is not cast and triggers nothing.
#[test]
fn a_cast_trigger_waits_for_the_cast() {
    passes_and_fails_on(
        "601/a-cast-trigger-waits-for-the-cast.scn",
        Mutation::CastTriggerIgnored,
    );
}

/// F4: a face-down permanent has no activated or triggered ability of its
/// printed face (CR 708.2a).
#[test]
fn a_face_down_permanent_has_no_printed_abilities() {
    passes_and_fails_on(
        "708/a-face-down-permanent-has-no-abilities.scn",
        Mutation::FaceDownShown,
    );
}

/// F4: a transformed permanent has its back face's activated and
/// triggered abilities, not its front face's (CR 712.6d).
#[test]
fn a_transformed_permanent_has_its_back_face_abilities() {
    passes_and_fails_on(
        "712/a-transformed-permanent-has-its-back-abilities.scn",
        Mutation::FacesIgnored,
    );
}
