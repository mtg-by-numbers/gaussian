//! Every scenario in the repo parses and dry-runs, every scenario runs on
//! gaussian's `CoreEngine` with no failure, and the ledger built from the
//! gaussian results shows `follows` for the ids those scenarios prove
//! (docs/hld/16-scenarios.md, "gaussian implements `Engine`"). Bazel declares
//! the inputs as data; Cargo finds them from CARGO_MANIFEST_DIR.

gx_alloc::install!();

use gx_scenario::{ledger, run};

#[test]
fn every_scenario_dry_runs_and_the_ledger_builds() {
    let root = ledger::root().expect("repo root with tools/spike/cr-ids.txt");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    assert!(
        inputs.pin.ids().len() > 3000,
        "pin has {} ids",
        inputs.pin.ids().len()
    );
    assert!(
        inputs.problems.is_empty(),
        "rule maps: {:?}",
        inputs.problems
    );
    assert_eq!(
        inputs.homes.len(),
        inputs.pin.ids().len(),
        "every id has a home"
    );

    let files = run::files(&root);
    assert!(files.len() >= 3, "found {} scenarios", files.len());
    let results: Vec<run::RunResult> = files
        .iter()
        .map(|p| run::run_file(&root, p, &inputs.pin, &mut run::DryEngine))
        .collect();
    for r in &results {
        assert_eq!(r.outcome, run::Outcome::Dry, "{}: {:?}", r.path, r.outcome);
    }
    assert!(
        results.iter().any(|r| r.seats == 4),
        "a four-seat scenario exists"
    );

    let rows = ledger::derive(&inputs.pin, &inputs.homes, &inputs.multi, &results);
    assert_eq!(rows.len(), inputs.pin.ids().len());
    assert!(
        rows.iter().all(|r| r.status != ledger::Status::Follows),
        "the dry engine proves nothing"
    );
    let cited = rows.iter().find(|r| r.id == "400.7").expect("400.7 row");
    assert_eq!(cited.dry, 1);
    let tsv = ledger::tsv(&rows);
    assert_eq!(tsv.lines().count(), rows.len() + 1);
}

/// Runs the whole corpus on one engine.
fn corpus_on(engine: impl Fn() -> run::CoreEngine) -> (ledger::Inputs, Vec<run::RunResult>) {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let results = run::files(&root)
        .iter()
        .map(|p| run::run_file(&root, p, &inputs.pin, &mut engine()))
        .collect();
    (inputs, results)
}

/// Every scenario passes on gaussian or stops at a statement it cannot run
/// yet (not-impl), never fails; every id a passing scenario proves (a
/// mutation naming it makes the scenario fail, REVIEW-228 F4) follows,
/// unless it is multiplayer and no four-seat scenario passes it, and no other
/// id follows. The expected outcomes come from the scenarios themselves
/// (REVIEW-219 F23).
#[test]
fn the_corpus_runs_on_the_core_engine() {
    let (inputs, raw) = corpus_on(run::CoreEngine::new);
    for r in &raw {
        assert!(
            matches!(r.outcome, run::Outcome::Pass | run::Outcome::NotImpl(_)),
            "{}: {:?}",
            r.path,
            r.outcome
        );
    }
    let root = ledger::root().expect("repo root");
    let results = run::prove(&root, &inputs.pin, raw);
    for r in &results {
        assert!(
            matches!(r.outcome, run::Outcome::Pass | run::Outcome::NotImpl(_)),
            "{}: {:?}",
            r.path,
            r.outcome
        );
    }
    let passing: Vec<&run::RunResult> = results
        .iter()
        .filter(|r| r.outcome == run::Outcome::Pass)
        .collect();
    assert!(!passing.is_empty(), "no scenario passes on gaussian");
    let rows = ledger::derive(&inputs.pin, &inputs.homes, &inputs.multi, &results);
    let status = |id: &str| rows.iter().find(|r| r.id == id).map(|r| r.status);
    for r in &passing {
        for id in &r.cites {
            let four = passing.iter().any(|p| p.seats >= 4 && p.cites.contains(id));
            if !inputs.multi.covers(id) || four {
                assert_eq!(
                    status(id),
                    Some(ledger::Status::Follows),
                    "CR {id} ({})",
                    r.path
                );
            }
        }
    }
    let named: Vec<&str> = run::engine::Mutation::ALL
        .iter()
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect();
    for row in rows.iter().filter(|r| r.status == ledger::Status::Follows) {
        assert!(
            named.contains(&row.id.as_str()),
            "CR {} follows with no mutation",
            row.id
        );
    }
}

/// The mutation check (AUDIT-w3 W3-7, REVIEW-219 F20, REVIEW-228 F4): on
/// each deliberately wrong engine, every scenario that passes on gaussian and
/// cites a rule the mutation breaks must fail, and at least one such
/// scenario exists.
#[test]
fn every_rule_claim_fails_on_an_engine_that_breaks_it() {
    let (_, good) = corpus_on(run::CoreEngine::new);
    for (m, ids) in run::engine::Mutation::ALL {
        let (_, bad) = corpus_on(|| run::CoreEngine::mutant(m));
        let mut claims = 0;
        let mut survivors = Vec::new();
        for (g, b) in good.iter().zip(&bad) {
            let claims_rule = g.cites.iter().any(|c| ids.contains(&c.as_str()));
            if g.outcome != run::Outcome::Pass || !claims_rule {
                continue;
            }
            claims += 1;
            if !matches!(b.outcome, run::Outcome::Fail(_)) {
                survivors.push(g.path.clone());
            }
        }
        assert!(claims > 0, "{m:?}: no passing scenario claims {ids:?}");
        assert!(survivors.is_empty(), "{m:?} survives {survivors:?}");
    }
}

/// The cast, activation and replacement mutations kill their scenarios at
/// a fact the rule fixes, not by a refusal the wrong engine happens to
/// meet: each named scenario fails on its mutation with the message given
/// (CR 601.2b, 601.2d, 601.2f, 605.1a, 605.3a, 117.3b, 117.3c, 608.2b,
/// 608.2c, 614.5, 616.1f, 800.4, 800.4k, 117.3a).
#[test]
fn the_cast_mutations_fail_at_the_fact_they_break() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases: [(M, &str, &str); 14] = [
        (M::AnnounceIgnored, "601/a-mode-is-announced.scn", "Mode"),
        (
            M::AnnounceIgnored,
            "601/x-is-announced-and-paid.scn",
            "Pool",
        ),
        (M::XLeftOut, "601/x-is-announced-and-paid.scn", "Pool"),
        (
            M::ShareShifted,
            "601/divided-shares-are-chosen-at-cast.scn",
            "refused",
        ),
        (
            M::AbilityWithoutStack,
            "602/an-ability-that-draws-uses-the-stack.scn",
            "Count",
        ),
        (
            M::ManaBitIgnored,
            "605/mana-ability-pays-during-a-cast.scn",
            "refused",
        ),
        (
            M::CastPassesPriority,
            "601/cast-one-target-and-resolve.scn",
            "Decision",
        ),
        (
            M::ResolvePassesPriority,
            "601/cast-one-target-and-resolve.scn",
            "Decision",
        ),
        (
            M::NoTargetRecheck,
            "608/illegal-target-no-effect.scn",
            "Life",
        ),
        (
            M::AppliedSetsDropped,
            "616/three-draw-replacements-apply-once-each.scn",
            "Life",
        ),
        (
            M::RestartSkipsOp,
            "608/a-resolving-draw-two-restarts-after-each-choice.scn",
            "Decision",
        ),
        (
            M::LeaveEndsGame,
            "800/a-departed-seat-is-skipped.scn",
            "Alive",
        ),
        (
            M::LeftSeatTakesTurn,
            "800/a-departed-seat-is-skipped.scn",
            "decides",
        ),
        (
            M::StepPassesPriority,
            "800/a-departed-seat-is-skipped.scn",
            "Decision",
        ),
    ];
    for (m, file, want) in cases {
        let path = root.join("scenarios").join(file);
        let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        let msg = format!("{:?}", r.outcome);
        assert!(
            matches!(r.outcome, run::Outcome::Fail(_)),
            "{m:?} {file}: {msg}"
        );
        assert!(msg.contains(want), "{m:?} {file}: {msg}");
    }
}
