//! Ledger derivation, the report and tickets, over inline inputs
//! (docs/hld/16-scenarios.md, LLD, Algorithms).

gx_alloc::install!();

use gx_scenario::dsl::Problem;
use gx_scenario::ledger::{self, Multiplayer, Pin, Status};
use gx_scenario::run::{self, DryEngine, Outcome, RunResult};
#[path = "ledger/alike.rs"]
mod alike;
#[path = "ledger/cert.rs"]
mod cert;
#[path = "ledger/credit.rs"]
mod credit;
#[path = "ledger/strength.rs"]
mod strength;
#[path = "ledger/suggest.rs"]
mod suggest;
#[path = "ledger/synthetic.rs"]
mod synthetic;
#[path = "ledger/variant_only.rs"]
mod variant_only;

const PIN: &str =
    "# ids\n101\n101.4\n119\n119.1\n119.1a\n119.3\n119.5\n400\n400.7\n400.7a\n400.7b\n400.7c\n";

const DOC: &str = "\
# A rules doc

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 101 | Group title | none | `definition` | none |
| 101.4 | APNAP | `gx-core::control::choose` order | `decision` | follows |
| 119, 119.1 | Life | `gx-core::control::game` start | `table` | follows |
| 119.1a | Team life | `gx-core::control::game`; plan: 15 | `deferred` | follows |
| 119.3 | Gain and lose | `gx-state::event` `GainLife` | `event` | follows |
| 119.5 | Set life | `gx-core::exec` `SET_LIFE` | `op` | follows |
| 400 | Group title | none | `definition` | none |
| 400.7 | New object | `gx-state::store` incarnation | `table` | follows |
| 400.7a-c | Carry | `gx-state::zone` carry table | `event` | unknown |
";

fn result(path: &str, cites: &[&str], seats: u8, outcome: Outcome) -> RunResult {
    RunResult {
        path: path.into(),
        name: path.into(),
        cites: cites.iter().map(|c| c.to_string()).collect(),
        seats,
        outcome,
        credit: gx_scenario::run::Credit::Own,
    }
}

fn fail() -> Outcome {
    Outcome::Fail(vec![Problem {
        line: 3,
        msg: "differs".into(),
    }])
}

#[test]
fn rule_maps_home_ranges_and_lists() {
    let pin = Pin::parse(PIN);
    assert_eq!(pin.ids().len(), 12);
    let (homes, problems) = ledger::rule_maps("docs/rules/x.md", DOC, &pin);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(homes.len(), 12);
    assert_eq!(homes["400.7b"].mechanism, "event");
    assert_eq!(homes["119.1"].at, "docs/rules/x.md:7");
    assert_eq!(homes["119.5"].module().as_deref(), Some("gx-core::exec"));
    assert_eq!(
        homes["101.4"].module().as_deref(),
        Some("gx-core::control::choose")
    );
    assert_eq!(homes["101"].module(), None);
}

#[test]
fn rule_map_problems_are_reported() {
    let pin = Pin::parse(PIN);
    let doc = "| CR | Subject | Home | Mechanism |\n|---|---|---|---|\n| 119.5 | a | `gx-core::exec` | `op` |\n| 119.5 | b | `gx-core::exec` | `op` |\n| 999.9 | c | none | `op` |\n";
    let (_, problems) = ledger::rule_maps("d.md", doc, &pin);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems[0].contains("already homed"));
    assert!(problems[1].contains("999.9"));
}

#[test]
fn statuses_follow_the_derivation() {
    let pin = Pin::parse(PIN);
    let (homes, _) = ledger::rule_maps("docs/rules/x.md", DOC, &pin);
    let multi = Multiplayer::parse("101.4\n# groups\n800\n");
    assert!(multi.covers("101.4") && multi.covers("800.4a") && !multi.covers("119.5"));
    let results = vec![
        result("scenarios/119/a.scn", &["119.5", "119.3"], 2, Outcome::Pass),
        result("scenarios/119/b.scn", &["119.3"], 2, fail()),
        result("scenarios/101/c.scn", &["101.4"], 2, Outcome::Pass),
        result("scenarios/400/d.scn", &["400.7"], 2, Outcome::Dry),
        result("scenarios/400/e.scn", &["400.7a"], 4, Outcome::Pass),
        result("scenarios/400/f.scn", &["400.7b"], 2, fail()),
    ];
    let rows = ledger::derive(&pin, &homes, &multi, &results);
    let st = |id: &str| rows.iter().find(|r| r.id == id).map(|r| r.status);
    assert_eq!(st("119.5"), Some(Status::Follows)); // passes, none fails
    assert_eq!(st("119.3"), Some(Status::Partial)); // one pass, one fail
    assert_eq!(st("101.4"), Some(Status::Partial)); // multiplayer, no four-seat pass
    assert_eq!(st("400.7"), Some(Status::NotImpl)); // dry proves nothing
    assert_eq!(st("400.7a"), Some(Status::Follows));
    assert_eq!(st("400.7b"), Some(Status::NotImpl)); // only failing
    assert_eq!(st("400.7c"), Some(Status::NotImpl));
    assert_eq!(st("119.1a"), Some(Status::Deferred));
    assert_eq!(st("101"), Some(Status::NA));
    assert_eq!(rows.len(), pin.ids().len());

    let tsv = ledger::tsv(&rows);
    let lines: Vec<&str> = tsv.lines().collect();
    assert_eq!(lines[0], ledger::TSV_HEADER);
    assert_eq!(lines.len(), 13);
    assert_eq!(
        lines[2],
        "101.4\tpartial\tgx-core::control::choose\tdecision\t1\t0\t0\tneeded\t-\tscenarios/101/c.scn\t-"
    );
    assert_eq!(
        tsv,
        ledger::tsv(&ledger::derive(&pin, &homes, &multi, &results))
    );
    assert_eq!(
        ledger::summary(&rows),
        "ledger: 12 ids; follows 2, partial 2, not-impl 5, n/a 2, deferred 1; follows edge 2, fixture only 0, switch-off or shared kill 0; partial shared mutant 0"
    );
}

#[test]
fn tickets_come_from_one_template() {
    let pin = Pin::parse(PIN);
    let (homes, _) = ledger::rule_maps("docs/rules/x.md", DOC, &pin);
    let multi = Multiplayer::parse("101.4\n");
    let results = vec![
        result("scenarios/101/c.scn", &["101.4"], 2, Outcome::Pass),
        result("scenarios/119/a.scn", &["119.5"], 2, Outcome::Pass),
    ];
    let rows = ledger::derive(&pin, &homes, &multi, &results);
    let row = |id: &str| rows.iter().find(|r| r.id == id).expect("row");
    assert_eq!(ledger::ticket(row("119.5")), None);
    assert_eq!(ledger::ticket(row("101")), None);
    let t = ledger::ticket(row("101.4")).expect("a ticket");
    assert!(t.starts_with("title: CR 101.4: partial in gx-core::control::choose\n"));
    assert!(t.contains("labels: area/core, ledger/partial\n"));
    assert!(t.contains("Scenarios: scenarios/101/c.scn\n"));
    assert!(t.contains("a passing four-seat scenario cites it"));
    let t = ledger::ticket(row("400.7c")).expect("a ticket");
    assert!(t.contains("labels: area/state, ledger/not-impl\n"));
    assert!(t.contains("Scenarios: none yet: write one under scenarios/400/\n"));
}

#[test]
fn affected_scenarios_follow_homes() {
    let pin = Pin::parse(PIN);
    let (homes, _) = ledger::rule_maps("docs/rules/x.md", DOC, &pin);
    let results = vec![
        result("scenarios/119/a.scn", &["119.5"], 2, Outcome::Pass),
        result("scenarios/400/d.scn", &["400.7"], 2, Outcome::Dry),
        result("scenarios/101/c.scn", &["101.4"], 4, Outcome::Pass),
    ];
    let aff = |c: &[&str]| ledger::affected(&homes, &results, c);
    assert_eq!(
        aff(&["crates/gx-core/src/exec.rs"]),
        vec!["scenarios/119/a.scn"]
    );
    assert_eq!(
        aff(&["crates/gx-core/src/control/choose.rs"]),
        vec!["scenarios/101/c.scn"]
    );
    assert_eq!(
        aff(&["crates/gx-core/src/lib.rs"]),
        vec!["scenarios/101/c.scn", "scenarios/119/a.scn"]
    );
    assert_eq!(
        aff(&["crates/gx-state/src/store/mod.rs"]),
        vec!["scenarios/400/d.scn"]
    );
    assert_eq!(aff(&["docs/rules/x.md"]).len(), 3);
    assert_eq!(aff(&["scenarios/400/d.scn"]), vec!["scenarios/400/d.scn"]);
    assert!(aff(&["README.md"]).is_empty());
}

#[test]
fn dry_run_checks_ids_seats_and_handles() {
    let pin = Pin::parse(PIN);
    let ok = "scenario a\ncites 119.5\nsource cr-rule 119.5\nseats 2\n[setup]\ncard p1 battlefield \"Bear\" as @b\nturn p1 main1\n[actions]\np1 op MOVE @b graveyard\n[expect]\nstale @b\n";
    let sc = gx_scenario::dsl::parse(ok).expect("parses");
    assert_eq!(run::run(&sc, &pin, &mut DryEngine), Outcome::Dry);

    let bad = "scenario a\ncites 119.9\nsource cr-rule 119.5\nseats 2\n[setup]\ncard p1 battlefield \" Bear\" as @b\ncard p3 hand \"Bear\" as @b\nturn p1 main1\n[actions]\np1 op MOVE @c graveyard\n[expect]\nlife p4 3\n";
    let sc = gx_scenario::dsl::parse(bad).expect("parses");
    let Outcome::Invalid(ps) = run::run(&sc, &pin, &mut DryEngine) else {
        panic!("must be invalid");
    };
    let lines: Vec<u32> = ps.iter().map(|p| p.line).collect();
    assert_eq!(lines, vec![2, 6, 7, 7, 10, 12], "{ps:?}");
}

/// #807: a mutant credits only the ids it breaks. `A` names 119.5 and
/// 119.3 and fails the 119.5 scenario on a fact, so 119.5 is proven; the
/// 119.3 scenario survives it, so its listing of 119.3 credits nothing. `B`
/// names 400.7a and kills its scenario only by a refused action, and `C`
/// names 101.4 and kills by a spent budget: neither credits anything.
#[test]
fn a_mutant_gets_no_credit_for_an_id_it_does_not_break() {
    use run::Failure;
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum M {
        A,
        B,
        C,
    }
    let good = vec![
        result("scenarios/119/a.scn", &["119.5"], 2, Outcome::Pass),
        result("scenarios/119/b.scn", &["119.3"], 2, Outcome::Pass),
        result("scenarios/400/e.scn", &["400.7a"], 2, Outcome::Pass),
        result("scenarios/101/c.scn", &["101.4"], 4, Outcome::Pass),
    ];
    let mutants: [(M, &[&str]); 3] = [
        (M::A, &["119.5", "119.3"]),
        (M::B, &["400.7a"]),
        (M::C, &["101.4"]),
    ];
    let out = run::prove_by(good, &mutants, &[], |m, r| match (m, r.path.as_str()) {
        (M::A, "scenarios/119/a.scn") => Some(Failure::Expectation),
        (M::A, _) => None,
        (M::B, _) => Some(Failure::Refused),
        (M::C, _) => Some(Failure::Budget),
    });
    let proven: Vec<&str> = out
        .iter()
        .filter(|r| r.outcome == Outcome::Pass)
        .flat_map(|r| r.cites.iter().map(String::as_str))
        .collect();
    assert_eq!(proven, vec!["119.5"]);
    let why = |path: &str| {
        out.iter()
            .find(|r| r.path == path)
            .map(|r| format!("{:?}", r.outcome))
            .unwrap_or_default()
    };
    assert!(why("scenarios/119/b.scn").starts_with("NotImpl"));
    assert!(why("scenarios/400/e.scn").contains("B: refused"));
    assert!(why("scenarios/101/c.scn").contains("C: budget"));
    let pin = Pin::parse(PIN);
    let (homes, _) = ledger::rule_maps("docs/rules/x.md", DOC, &pin);
    let rows = ledger::derive(&pin, &homes, &Multiplayer::parse("101.4\n"), &out);
    let st = |id: &str| rows.iter().find(|r| r.id == id).map(|r| r.status);
    assert_eq!(st("119.5"), Some(Status::Follows));
    assert_eq!(st("119.3"), Some(Status::NotImpl));
    assert_eq!(st("400.7a"), Some(Status::NotImpl));
    assert_eq!(st("101.4"), Some(Status::NotImpl));
}

/// #807: the runner names why a run failed; a differing fact is the cause
/// even when a refusal stops the run after it.
#[test]
fn a_failure_names_its_cause() {
    use gx_scenario::dsl::{self, Action, Expect, Lined, Scenario, TapeEntry};
    use run::{Engine, Failure, Observed, Refusal};
    struct E {
        differs: bool,
        refuse: bool,
        cost: u32,
    }
    impl Engine for E {
        fn setup(&mut self, _sc: &Scenario) -> Result<(), Lined<Refusal>> {
            Ok(())
        }
        fn tape(&mut self, _t: &TapeEntry) -> Result<(), Refusal> {
            Ok(())
        }
        fn apply(&mut self, _a: &Action) -> Result<u32, Refusal> {
            if self.refuse {
                Err(Refusal::Refused("no".into()))
            } else {
                Ok(self.cost)
            }
        }
        fn observe(&mut self, _e: &Expect) -> Observed {
            if self.differs {
                Observed::Differs("1".into())
            } else {
                Observed::Holds
            }
        }
    }
    let text = "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n[setup]\nturn p1 main1\n[expect]\nlife p1 20\n[actions]\np1 pass\n[expect]\nlife p1 20\n";
    let sc = dsl::parse(text).expect("parses");
    let pin = Pin::parse("119.5\n");
    let cause = |differs, refuse, cost| {
        let mut e = E {
            differs,
            refuse,
            cost,
        };
        run::run_traced(&sc, &pin, &mut e).1
    };
    assert_eq!(cause(false, false, 1), None);
    assert_eq!(cause(true, false, 1), Some(Failure::Expectation));
    assert_eq!(cause(false, true, 1), Some(Failure::Refused));
    assert_eq!(cause(true, true, 1), Some(Failure::Expectation));
    assert_eq!(cause(false, false, u32::MAX), Some(Failure::Budget));
}

/// #807: an unobservable id reads `n/a` though a pass proves it, and a bare
/// title that would follow reads `partial` while a subrule that is not
/// `n/a` or `deferred` does not follow.
#[test]
fn titles_follow_their_subrules_and_unobservable_ids_are_na() {
    let pin = Pin::parse(PIN);
    let (homes, _) = ledger::rule_maps("docs/rules/x.md", DOC, &pin);
    assert_eq!(
        ledger::subrules(&pin, "400.7"),
        ["400.7a", "400.7b", "400.7c"]
    );
    assert_eq!(ledger::subrules(&pin, "119.1"), ["119.1a"]);
    assert!(ledger::subrules(&pin, "119.5").is_empty());
    let (un, problems) = ledger::Unobservable::parse(
        "# why\n400.7c bits are OR'd\n999.1 x\n119.3\n",
        &pin,
        "scenarios/unobservable.txt",
    );
    assert_eq!(problems.len(), 2, "{problems:?}");
    let multi = Multiplayer::default();
    let pass = |cites: &[&str]| result("scenarios/400/p.scn", cites, 2, Outcome::Pass);
    let st = |results: &[RunResult], id: &str| {
        ledger::derive_with(&pin, &homes, &multi, &un, results)
            .into_iter()
            .find(|r| r.id == id)
            .map(|r| r.status)
    };
    let some = [pass(&["400.7", "400.7a", "400.7c"])];
    assert_eq!(st(&some, "400.7c"), Some(Status::NA));
    assert_eq!(st(&some, "400.7"), Some(Status::Partial)); // 400.7b does not follow
    let all = [pass(&["400.7", "400.7a", "400.7b"])];
    assert_eq!(st(&all, "400.7"), Some(Status::Follows)); // 400.7c is n/a
    let deferred = [pass(&["119.1"])];
    assert_eq!(st(&deferred, "119.1"), Some(Status::Follows)); // 119.1a is deferred
}

#[test]
fn reference_status_does_not_drive_ledger_status() {
    use run::Failure;

    let pin = Pin::parse(PIN);
    let doc = "\
| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 101.4 | APNAP | `gx-core::control::choose` | `decision` | follows |
| 119.1 | Life | `gx-core::control::game` | `table` | follows |
| 119.3 | Gain and lose | `gx-state::event` | `event` | partial: reference gap |
| 119.5 | Set life | `gx-core::exec` | `op` | not-impl: absent in reference |
| 400.7 | New object | `gx-state::store` | `table` | follows |
| 400.7a | Carry a | `gx-state::zone` | `event` | partial |
| 400.7b | Carry b | `gx-state::zone` | `event` | not-impl |
| 400.7c | Carry c | `gx-state::zone` | `event` | follows |
";
    let (homes, problems) = ledger::rule_maps("docs/rules/x.md", doc, &pin);
    assert!(problems.is_empty(), "{problems:?}");
    // Reference column is preserved as information only.
    assert_eq!(homes["119.3"].row_status, "partial: reference gap");
    assert_eq!(homes["119.5"].row_status, "not-impl: absent in reference");

    let multi = Multiplayer::default();
    let raw = vec![
        result("scenarios/119/unproven.scn", &["119.1"], 2, Outcome::Pass),
        result("scenarios/119/a.scn", &["119.3", "119.5"], 4, Outcome::Pass),
        result(
            "scenarios/400/a.scn",
            &["400.7", "400.7a", "400.7b", "400.7c"],
            2,
            Outcome::Pass,
        ),
    ];
    // One row per id: a kill credits one id (16 "One id per kill").
    let mutants: [(&str, &[&str]); 6] = [
        ("GainMutant", &["119.3"]),
        ("SetMutant", &["119.5"]),
        ("ZoneMutant", &["400.7"]),
        ("CarryA", &["400.7a"]),
        ("CarryB", &["400.7b"]),
        ("CarryC", &["400.7c"]),
    ];
    let proved = run::prove_by(raw, &mutants, &[], |_, r| {
        (r.path != "scenarios/119/unproven.scn").then_some(Failure::Expectation)
    });
    let rows = ledger::derive(&pin, &homes, &multi, &proved);
    let st = |id: &str| rows.iter().find(|r| r.id == id).map(|r| r.status);

    // Rules with passing scenarios and killing mutants follow even when the
    // reference column says `partial` or `not-impl`.
    assert_eq!(st("119.3"), Some(Status::Follows));
    assert_eq!(st("119.5"), Some(Status::Follows));
    assert_eq!(st("400.7a"), Some(Status::Follows));
    assert_eq!(st("400.7b"), Some(Status::Follows));
    assert_eq!(st("400.7c"), Some(Status::Follows));
    assert_eq!(st("400.7"), Some(Status::Follows));

    // A rule whose reference cell says `follows` with no scenario (101.4) or
    // with a scenario that no mutant kills (119.1) is NOT proven.
    assert_eq!(st("101.4"), Some(Status::NotImpl));
    assert_eq!(st("119.1"), Some(Status::NotImpl));
}

#[test]
fn follows_with_incomplete_note_is_a_lint_error() {
    let pin = Pin::parse(PIN);
    let doc = "\
| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 119.1 | Waits | `gx-core::exec` | `op` | follows: the trigger waits on 119.3 |
| 119.3 | Not built | `gx-core::exec` | `op` | follows: other check is not built |
| 119.5 | Not yet | `gx-core::exec` | `op` | follows: second case not yet handled |
| 400.7a | Wait plural | `gx-state::zone` | `event` | follows: two triggers wait on 400.7 |
| 400.7b | Partial waits | `gx-state::zone` | `event` | partial: waits on 400.7c |
| 400.7c | Clean | `gx-state::zone` | `event` | follows: complete |
";
    let (_, problems) = ledger::rule_maps("docs/rules/x.md", doc, &pin);
    assert_eq!(problems.len(), 4, "{problems:?}");
    assert!(problems[0].contains("docs/rules/x.md:3") && problems[0].contains("119.1"));
    assert!(problems[1].contains("docs/rules/x.md:4") && problems[1].contains("119.3"));
    assert!(problems[2].contains("docs/rules/x.md:5") && problems[2].contains("119.5"));
    assert!(problems[3].contains("docs/rules/x.md:6") && problems[3].contains("400.7a"));
}

#[test]
fn a_reference_status_cell_names_no_mutant() {
    use run::engine::Mutation;

    let pin = Pin::parse(PIN);
    let mutant = Mutation::NoHaste;
    let doc = format!(
        "\
| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 119.1 | Clean | `gx-core::exec` | `op` | follows: reference checks life in apply_player.go |
| 119.3 | Mutant | `gx-core::exec` | `op` | follows: proved (`{mutant}`) |
"
    );
    let (_, problems) = ledger::rule_maps("docs/rules/x.md", &doc, &pin);
    assert_eq!(
        problems,
        vec![format!(
            "docs/rules/x.md:4: Reference status names this engine's mutant {mutant}"
        )]
    );
}

#[test]
fn run_real_runs_every_scenario_on_the_core_engine() {
    let root = ledger::root().expect("repo root with tools/spike/cr-ids.txt");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let expected = run::files(&root);
    let results = run::run_real(&root, &inputs.pin);
    assert_eq!(results.len(), expected.len());
    assert!(!results.is_empty(), "corpus has scenarios");
    for r in &results {
        assert_ne!(
            r.outcome,
            Outcome::Dry,
            "{}: run_real must use the real engine",
            r.path
        );
    }
}

#[test]
fn verdict_line_formats_passing_and_failing_corpus_scenarios() {
    use run::engine::Mutation;

    let root = ledger::root().expect("repo root with tools/spike/cr-ids.txt");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let rel = "scenarios/119/a-duel-starts-at-twenty.scn";
    let path = root.join(rel);

    let (pass_res, pass_cause) =
        run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    let pass_line = run::verdict_line(&pass_res, pass_cause);
    let pass_fields: Vec<&str> = pass_line.split('\t').collect();
    assert_eq!(pass_fields, vec![rel, "pass", "-", "-"]);

    let (fail_res, fail_cause) = run::run_file_traced(
        &root,
        &path,
        &inputs.pin,
        &mut run::CoreEngine::mutant(Mutation::StartThirty),
    );
    let fail_line = run::verdict_line(&fail_res, fail_cause);
    let fail_fields: Vec<&str> = fail_line.split('\t').collect();
    assert_eq!(fail_fields.len(), 4, "{fail_line:?}");
    assert_eq!(fail_fields[0], rel);
    assert_eq!(fail_fields[1], "fail");
    assert_eq!(fail_fields[2], "expectation");
    assert!(fail_fields[3].starts_with("line 22: "), "{fail_line:?}");
    assert!(!fail_line.contains('\n'), "{fail_line:?}");
}

#[test]
fn verdict_line_handles_other_outcomes_and_sanitizes_tabs_and_newlines() {
    use run::Failure;

    let dry = run::verdict_line(
        &result("scenarios/119/a.scn", &["119.1"], 2, Outcome::Dry),
        None,
    );
    assert_eq!(dry, "scenarios/119/a.scn\tdry\t-\t-");

    let not_impl = run::verdict_line(
        &result(
            "scenarios/119/a.scn",
            &["119.1"],
            2,
            Outcome::NotImpl(vec![Problem {
                line: 7,
                msg: "unbuilt\tverb\nnext".into(),
            }]),
        ),
        None,
    );
    assert_eq!(
        not_impl.split('\t').collect::<Vec<_>>(),
        vec![
            "scenarios/119/a.scn",
            "not-impl",
            "-",
            "line 7: unbuilt verb next"
        ]
    );

    let invalid = run::verdict_line(
        &result(
            "scenarios/119/a.scn",
            &["119.1"],
            2,
            Outcome::Invalid(vec![Problem {
                line: 2,
                msg: "bad id".into(),
            }]),
        ),
        None,
    );
    assert_eq!(
        invalid.split('\t').collect::<Vec<_>>(),
        vec!["scenarios/119/a.scn", "invalid", "-", "line 2: bad id"]
    );

    let panic = run::verdict_line(
        &result(
            "scenarios/119/a.scn",
            &["119.1"],
            2,
            Outcome::Fail(vec![Problem {
                line: 0,
                msg: "boom\nline".into(),
            }]),
        ),
        Some(Failure::Panic),
    );
    assert_eq!(
        panic.split('\t').collect::<Vec<_>>(),
        vec!["scenarios/119/a.scn", "panic", "panic", "line 0: boom line"]
    );
}

/// Trample over planeswalkers (CR 702.19c, 702.19e) and plain trample into a
/// planeswalker (CR 702.19f) mutants kill their scenarios on `[expect]` facts,
/// never by a refusal.
#[test]
fn trample_over_pw_mutants_fail_at_expect() {
    use gx_scenario::run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");

    let cases: &[(&str, M, &[&str])] = &[
        (
            "scenarios/702/trample-over-planeswalkers-excess-goes-to-its-controller.scn",
            M::TrampleOverPwIsPlain,
            &["Decision", "choose", "priority"],
        ),
        (
            "scenarios/702/trample-over-planeswalkers-hits-controller-when-planeswalker-leaves.scn",
            M::TrampleOverPwIsPlain,
            &["Decision", "choose", "priority"],
        ),
        (
            "scenarios/702/plain-trample-into-a-planeswalker-sends-nothing-to-its-controller.scn",
            M::PlainTrampleOverflows,
            &["Decision", "priority", "choose"],
        ),
        (
            "scenarios/702/plain-trample-sends-nothing-past-a-removed-planeswalker.scn",
            M::PlainTrampleOverflows,
            &["Decision", "priority", "choose"],
        ),
    ];
    for &(rel, m, needles) in cases {
        let path = root.join(rel);
        let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, Outcome::Pass, "{rel}");
        let mut bad_e = run::CoreEngine::mutant(m);
        let (bad, why) = run::run_file_traced(&root, &path, &inputs.pin, &mut bad_e);
        assert_eq!(
            why,
            Some(run::Failure::Expectation),
            "{rel} on {m}: {bad:?}"
        );
        let msg = format!("{:?}", bad.outcome);
        for n in needles {
            assert!(msg.contains(n), "{rel} on {m}: expected {n:?} in {msg}");
        }
    }
}

/// A claim-scoped mutant row is tried only on its named scenario stems and
/// credits only the ids of the row that each named scenario cites; other
/// scenarios citing the same id are not tried or credited by it, while a
/// rule-wide row continues to apply to every scenario citing its ids.
#[test]
fn scoped_mutant_credits_only_its_named_scenario() {
    use run::Failure;
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum M {
        Wide,
        Scoped,
    }
    let good = vec![
        result(
            "scenarios/119/named.scn",
            &["119.5", "119.3"],
            2,
            Outcome::Pass,
        ),
        result("scenarios/119/sibling.scn", &["119.5"], 2, Outcome::Pass),
        result("scenarios/400/wide-a.scn", &["400.7a"], 2, Outcome::Pass),
        result("scenarios/400/wide-b.scn", &["400.7a"], 2, Outcome::Pass),
    ];
    let mutants: [(M, &[&str]); 1] = [(M::Wide, &["400.7a"])];
    let scoped: [(M, &[&str], &[&str]); 1] = [(M::Scoped, &["119.5", "119.1"], &["named"])];
    let mut tried: Vec<(M, String)> = Vec::new();
    let out = run::prove_by(good, &mutants, &scoped, |m, r| {
        tried.push((m, r.path.clone()));
        Some(Failure::Expectation)
    });

    // Scoped row was tried only on `named`, never on `sibling`.
    assert_eq!(
        tried,
        vec![
            (M::Scoped, "scenarios/119/named.scn".to_string()),
            (M::Wide, "scenarios/400/wide-a.scn".to_string()),
            (M::Wide, "scenarios/400/wide-b.scn".to_string()),
        ]
    );

    // `named` proves 119.5 (cited & in scoped row) and leaves 119.3 unproven
    // (not in scoped row); 119.1 (in scoped row but not cited) is not credited.
    let named_pass: Vec<&str> = out
        .iter()
        .filter(|r| r.path == "scenarios/119/named.scn" && r.outcome == Outcome::Pass)
        .flat_map(|r| r.cites.iter().map(String::as_str))
        .collect();
    assert_eq!(named_pass, vec!["119.5"]);
    let named_unproven: Vec<&str> = out
        .iter()
        .filter(|r| r.path == "scenarios/119/named.scn" && matches!(r.outcome, Outcome::NotImpl(_)))
        .flat_map(|r| r.cites.iter().map(String::as_str))
        .collect();
    assert_eq!(named_unproven, vec!["119.3"]);

    // `sibling` cites 119.5 too, but is not named by the scoped row, so it is
    // not credited.
    assert!(
        !out.iter()
            .any(|r| r.path == "scenarios/119/sibling.scn" && r.outcome == Outcome::Pass)
    );
    assert!(out.iter().any(|r| {
        r.path == "scenarios/119/sibling.scn"
            && matches!(r.outcome, Outcome::NotImpl(_))
            && r.cites == vec!["119.5"]
    }));

    // Rule-wide row still credits both scenarios citing 400.7a.
    let wide_passes: Vec<&str> = out
        .iter()
        .filter(|r| r.outcome == Outcome::Pass && r.cites == vec!["400.7a"])
        .map(|r| r.path.as_str())
        .collect();
    assert_eq!(
        wide_passes,
        vec!["scenarios/400/wide-a.scn", "scenarios/400/wide-b.scn"]
    );
}

/// #1213 (item 3): `DepartedLifeReadsZero` kills
/// `a-departed-seat-reports-last-known-life` (CR 800.4i) at `life p1 73`
/// (line 56), and leaves `a-departed-seat-gains-no-life` untouched.
#[test]
fn departed_life_reads_zero_fails_at_life_expectation() {
    use gx_scenario::run::{self, CoreEngine, Failure, Outcome, engine::Mutation as M};
    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;
    let path = root.join("scenarios/800/a-departed-seat-reports-last-known-life.scn");
    let good = run::run_file(&root, &path, &pin, &mut CoreEngine::new());
    assert_eq!(good.outcome, Outcome::Pass);
    let mut eng = CoreEngine::mutant(M::DepartedLifeReadsZero);
    let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut eng);
    assert_eq!(why, Some(Failure::Expectation), "{bad:?}");
    let Outcome::Fail(p) = &bad.outcome else {
        panic!("expected failure, got {:?}", bad.outcome);
    };
    assert_eq!(
        (p[0].line, p[0].msg.as_str()),
        (56, "expected Life(Seat(0), 73), engine has life 40")
    );
    let sibling = root.join("scenarios/800/a-departed-seat-gains-no-life.scn");
    assert_eq!(
        run::run_file(&root, &sibling, &pin, &mut eng).outcome,
        Outcome::Pass
    );
}

/// CR 701.20a: the reveal-to-first-seat mutant rewrites a routine's `REVEAL`
/// into a `LOOK_AT` the engine assembles, so a routine that reveals a card to
/// every seat is killed on its `known` facts, never by a refused setup.
#[test]
fn reveal_to_first_seat_mutant_fails_a_routine_reveal_at_expect() {
    use gx_scenario::run::engine::Mutation;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let rel = "scenarios/701/explore-a-nonland-gives-a-counter-and-may-bin-it.scn";
    let path = root.join(rel);
    let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(good.outcome, Outcome::Pass, "{rel}");
    let m = Mutation::by_name("RevealToFirstSeat").expect("mutant");
    let mut bad_e = run::CoreEngine::mutant(m);
    let (bad, why) = run::run_file_traced(&root, &path, &inputs.pin, &mut bad_e);
    assert_eq!(why, Some(run::Failure::Expectation), "{rel}: {bad:?}");
    let msg = format!("{:?}", bad.outcome);
    assert!(msg.contains("known mask"), "{rel}: {msg}");
}
