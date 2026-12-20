//! `offered amount LO..HI`, `offered amount N` and `not-offered amount N`
//! (#6307): the amounts a damage division ask offers (CR 510.1c, 702.19b).
//! The parse forms and their refusals, the hand-written scenario on the real
//! engine, a wrong range that differs, and a wrong engine whose lethal skips
//! another attacker's damage (CR 702.19b) dying on the range line.

gx_alloc::install!();

use gx_scenario::dsl::{self, Arg, Expect, Step, Verb};
use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

const SCN: &str = "scenarios/702/a-tramplers-damage-ask-offers-its-lethal-to-its-power.scn";

/// The scenario's `[expect]` facts parsed from `tail` after a bare header.
fn facts(tail: &str) -> Result<Vec<Expect>, dsl::Problem> {
    let head = "scenario s\ncites 510.1c\nsource cr-rule 510.1c\nseats 2\nformat duel\n";
    let sc = dsl::parse(&format!("{head}[setup]\nturn p1 main1\n[expect]\n{tail}"))?;
    Ok(sc
        .steps
        .into_iter()
        .filter_map(|s| match s.item {
            Step::Expect(e) => Some(e),
            _ => None,
        })
        .collect())
}

fn amount(want: bool, ns: &[i64]) -> Expect {
    let mut args = vec![Arg::Word("amount".into())];
    args.extend(ns.iter().map(|&n| Arg::Int(n)));
    Expect::Offered(want, Verb::Choose, args)
}

#[test]
fn the_amount_forms_parse_and_a_bad_one_is_refused() {
    let got = facts("offered amount 2..5\noffered amount 3\nnot-offered amount 0\n").unwrap();
    assert_eq!(
        got,
        vec![
            amount(true, &[2, 5]),
            amount(true, &[3]),
            amount(false, &[0])
        ]
    );
    for bad in [
        "offered amount",
        "offered amount x",
        "offered amount 5..2",
        "offered amount 1..",
        "offered amount -1",
        "offered amount 0..5000",
        "not-offered amount 1..3",
    ] {
        assert!(facts(bad).is_err(), "{bad:?} must be refused");
    }
}

/// The scenario's text with `from` replaced by `to`, run on `engine`.
fn run_with(from: &str, to: &str, engine: &mut run::CoreEngine) -> run::Outcome {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let text = std::fs::read_to_string(root.join(SCN)).expect("scenario readable");
    assert!(text.contains(from), "{from:?} in {SCN}");
    let sc = dsl::parse(&text.replacen(from, to, 1)).expect("scenario parses");
    run::run(&sc, &inputs.pin, engine)
}

/// The first failing fact's line, its problem text.
fn failure(o: &run::Outcome) -> (u32, String) {
    match o {
        run::Outcome::Fail(ps) => ps.first().map_or((0, String::new()), |p| (p.line, p.to_string())),
        other => panic!("expected Fail, got {other:?}"),
    }
}

fn line_of(want: &str) -> u32 {
    let root = ledger::root().expect("repo root");
    let text = std::fs::read_to_string(root.join(SCN)).expect("scenario readable");
    let i = text.lines().position(|l| l.trim() == want);
    i.unwrap_or_else(|| panic!("no line {want:?}")) as u32 + 1
}

#[test]
fn the_scenario_passes_and_a_wrong_range_or_amount_differs() {
    let same = run_with("offered amount 2..5", "offered amount 2..5", &mut run::CoreEngine::new());
    assert_eq!(same, run::Outcome::Pass);
    for (from, to) in [
        ("offered amount 2..5", "offered amount 1..5"),
        ("offered amount 2..5", "offered amount 2..4"),
        ("offered amount 2..5", "offered amount 3..5"),
        ("offered amount 2\n", "offered amount 6\n"),
        ("not-offered amount 1", "not-offered amount 3"),
    ] {
        let o = run_with(from, to, &mut run::CoreEngine::new());
        let (line, msg) = failure(&o);
        assert_eq!(line, line_of(from.trim()), "{to:?} fails on its own line: {msg}");
        assert!(msg.contains("2..5"), "{to:?} reports the offered amounts: {msg}");
    }
}

#[test]
fn a_lethal_that_skips_the_other_attackers_damage_dies_on_the_range() {
    let m = Mutation::by_name("TrampleLethalMarkedOnly").expect("registered");
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let (bad, why) =
        run::run_file_traced(&root, &root.join(SCN), &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert_eq!(why, Some(run::Failure::Expectation), "{:?}", bad.outcome);
    let (line, msg) = failure(&bad.outcome);
    assert_eq!(line, line_of("offered amount 2..5"), "{msg}");
    assert!(msg.contains("amounts 4..5"), "{msg}");
}
