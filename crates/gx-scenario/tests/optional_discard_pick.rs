//! "You may discard a card. If you do, ..." (CR 608.2d, 701.9a, 603.5) is one
//! pick list of the hand and a decline, not a yes or no and then a pick: the
//! real-card scenarios pose one decision of three options with two cards in
//! hand. Needs the pinned release.

gx_alloc::install!();

use gx_scenario::ledger;
use gx_scenario::run::{self, CoreEngine, Outcome, engine::Mutation};

const FILES: [&str; 3] = [
    "scenarios/118/a-real-optional-discard-is-one-pick-list-and-a-pick-draws.scn",
    "scenarios/118/a-real-optional-discard-declined-does-nothing.scn",
    "scenarios/118/a-real-unless-discard-or-filter-is-one-pick-list.scn",
];

#[test]
fn an_optional_discard_is_one_pick_list() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("optional_discard_pick: no .cards/oracle-grammar; skipped");
        return;
    }
    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;
    for file in FILES {
        let path = root.join(file);
        let r = run::run_file(&root, &path, &pin, &mut CoreEngine::new());
        assert_eq!(r.outcome, Outcome::Pass, "{file}");
    }
    let path = root.join(FILES[2]);
    let bad = run::run_file(
        &root,
        &path,
        &pin,
        &mut CoreEngine::mutant(Mutation::MaySetAsksYesNo),
    );
    assert!(matches!(bad.outcome, Outcome::Fail(_)), "{:?}", bad.outcome);
}
