//! A payment made by a pick among the cards a mill took (CR 118.12, 608.2c):
//! the real-card scenarios pass, and the wrong compile that reads a declined
//! pick as paid fails the one that declines. Needs the pinned release.

gx_alloc::install!();

use gx_scenario::ledger;
use gx_scenario::run::{self, CoreEngine, Outcome, engine::Mutation};

const PICKED: &str = "scenarios/118/a-real-mill-payment-puts-a-milled-land-in-hand.scn";
const DECLINED: &str = "scenarios/118/a-real-mill-payment-declined-gets-a-counter.scn";

#[test]
fn the_pick_pays_and_a_decline_does_not() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("chosen_pay_mutant: no .cards/oracle-grammar; skipped");
        return;
    }
    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;
    for file in [PICKED, DECLINED] {
        let path = root.join(file);
        let good = run::run_file(&root, &path, &pin, &mut CoreEngine::new());
        assert_eq!(good.outcome, Outcome::Pass, "{file}");
    }
    let path = root.join(DECLINED);
    let bad = run::run_file(
        &root,
        &path,
        &pin,
        &mut CoreEngine::mutant(Mutation::ChosenPayAlwaysPaid),
    );
    assert!(matches!(bad.outcome, Outcome::Fail(_)), "{:?}", bad.outcome);
}
