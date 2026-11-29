//! The run loop when an engine stops a run (docs/hld/16-scenarios.md, "The run
//! loop", "Failure modes"; REVIEW-219 F8, F18): an expectation that already
//! differed fails the scenario whatever stops it later, and `not-impl` is its
//! own outcome that the ledger counts as `dry`.

gx_alloc::install!();

use gx_scenario::dsl::{self, Action, Expect, Scenario, TapeEntry};
use gx_scenario::ledger::Pin;
use gx_scenario::run::{self, Engine, Observed, Outcome, Refusal};

/// Every fact differs; every tape result and action is not-impl.
struct Stub;

impl Engine for Stub {
    fn setup(&mut self, _sc: &Scenario) -> Result<(), dsl::Lined<Refusal>> {
        Ok(())
    }
    fn tape(&mut self, _e: &TapeEntry) -> Result<(), Refusal> {
        Err(Refusal::NotImpl("no tape".into()))
    }
    fn apply(&mut self, _a: &Action) -> Result<u32, Refusal> {
        Err(Refusal::NotImpl("no action".into()))
    }
    fn observe(&mut self, _e: &Expect) -> Observed {
        Observed::Differs("always".into())
    }
}

fn outcome(body: &str) -> Outcome {
    let text = format!(
        "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n[setup]\nturn p1 main1\n{body}"
    );
    let sc = dsl::parse(&text).expect("parses");
    run::run(&sc, &Pin::parse("119.5\n"), &mut Stub)
}

/// F8: a not-impl tape result after a differing fact keeps the failure.
#[test]
fn a_not_impl_tape_after_a_failure_still_fails() {
    let o = outcome("[expect]\nlife p1 1\n[actions]\ntape coin heads\n[expect]\nlife p1 2\n");
    let Outcome::Fail(ps) = o else {
        panic!("{o:?}")
    };
    assert_eq!(ps.iter().map(|p| p.line).collect::<Vec<_>>(), vec![8]);
}

/// The same for a not-impl action; with nothing differing first, the run is not-impl.
#[test]
fn not_impl_only_when_nothing_failed_first() {
    assert!(matches!(
        outcome("[expect]\nlife p1 1\n[actions]\np1 pass\n[expect]\nlife p1 2\n"),
        Outcome::Fail(_)
    ));
    let o = outcome("[actions]\ntape coin heads\n[expect]\nlife p1 2\n");
    assert!(
        matches!(&o, Outcome::NotImpl(ps) if ps[0].line == 8),
        "{o:?}"
    );
}

/// F18: 16's five outcomes; `not-impl` counts in the ledger's `dry` column.
#[test]
fn not_impl_is_named_and_counted_as_dry() {
    let ni = Outcome::NotImpl(Vec::new());
    assert_eq!((ni.name(), ni.word()), ("not-impl", "dry"));
    let names = [
        Outcome::Pass,
        Outcome::Fail(Vec::new()),
        Outcome::Dry,
        Outcome::Invalid(Vec::new()),
    ]
    .map(|o| o.name());
    assert_eq!(names, ["pass", "fail", "dry", "invalid"]);
}
