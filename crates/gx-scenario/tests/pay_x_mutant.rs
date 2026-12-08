//! A resolving payment of `{X}` (CR 107.3a, 118.12a): the real-card scenario
//! passes, and the wrong engine that pays an X of 0 fails it. Needs the
//! pinned release.

gx_alloc::install!();

use gx_scenario::ledger;
use gx_scenario::run::{self, CoreEngine, Outcome, engine::Mutation};

const FILE: &str = "scenarios/118/a-real-counterspell-asks-for-the-announced-x.scn";

#[test]
fn the_announced_x_is_paid_and_x_zero_is_not() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("pay_x_mutant: no .cards/oracle-grammar; skipped");
        return;
    }
    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;
    let path = root.join(FILE);
    let good = run::run_file(&root, &path, &pin, &mut CoreEngine::new());
    assert_eq!(good.outcome, Outcome::Pass, "{FILE}");
    let bad = run::run_file(
        &root,
        &path,
        &pin,
        &mut CoreEngine::mutant(Mutation::PayXIgnored),
    );
    assert!(matches!(bad.outcome, Outcome::Fail(_)), "{:?}", bad.outcome);
}
