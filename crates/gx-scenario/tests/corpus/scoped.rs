//! Claim-scoped mutation checks (`Mutation::scoped`), split out of
//! `tests/corpus.rs`.

use std::path::Path;

use gx_scenario::{ledger, run};

/// Validates one `SCOPED` row against the clean corpus results `good` and a
/// kill runner; returns an error message on any violation.
fn validate_scoped_row<M: std::fmt::Debug>(
    m: M,
    ids: &[&str],
    stems: &[&str],
    good: &[run::RunResult],
    mut run_mutant: impl FnMut(&run::RunResult) -> (run::RunResult, Option<run::Failure>),
) -> Result<(), String> {
    if ids.is_empty() {
        return Err(format!("{m:?}: scoped row names no CR ids"));
    }
    if stems.is_empty() {
        return Err(format!("{m:?}: scoped row names no scenarios"));
    }
    let mut covered = vec![false; ids.len()];
    for &stem in stems {
        let matches: Vec<&run::RunResult> = good
            .iter()
            .filter(|g| Path::new(&g.path).file_stem().and_then(|s| s.to_str()) == Some(stem))
            .collect();
        if matches.is_empty() {
            return Err(format!("{m:?}: named scenario {stem:?} does not exist"));
        }
        if matches.len() > 1 {
            let paths: Vec<&str> = matches.iter().map(|g| g.path.as_str()).collect();
            return Err(format!(
                "{m:?}: named scenario stem {stem:?} matches multiple files: {paths:?}"
            ));
        }
        let g = matches[0];
        if g.outcome != run::Outcome::Pass {
            return Err(format!(
                "{m:?}: named scenario {} did not pass on the real engine: {:?}",
                g.path, g.outcome
            ));
        }
        let mut matched_id = false;
        for (i, id) in ids.iter().enumerate() {
            if g.cites.iter().any(|c| c == id) {
                covered[i] = true;
                matched_id = true;
            }
        }
        if !matched_id {
            return Err(format!(
                "{m:?}: named scenario {} cites {:?}, none of {ids:?}",
                g.path, g.cites
            ));
        }
        let (b, why) = run_mutant(g);
        if why != Some(run::Failure::Expectation) {
            return Err(format!(
                "{m:?}: named scenario {} failed with {why:?}, not expectation: {:?}",
                g.path, b.outcome
            ));
        }
    }
    let uncovered: Vec<&str> = ids
        .iter()
        .zip(&covered)
        .filter_map(|(&id, &hit)| (!hit).then_some(id))
        .collect();
    if !uncovered.is_empty() {
        return Err(format!(
            "{m:?}: CR ids {uncovered:?} are not cited by any named scenario in {stems:?}"
        ));
    }
    Ok(())
}

/// Checks the shard's claim-scoped mutations (`Mutation::scoped`) against the
/// clean corpus results `good`.
pub(super) fn check_scoped_shard(
    root: &Path,
    inputs: &ledger::Inputs,
    good: &[run::RunResult],
    shard: usize,
    shards: usize,
) {
    assert!(
        gx_state::mutant::LIVE
            || run::engine::Mutation::variants().all(|m| m.engine_point().is_none()),
        "engine points are compiled out; run the corpus in a debug build"
    );
    for (m, ids, stems) in run::engine::Mutation::scoped()
        .enumerate()
        .filter(|(i, _)| i % shards == shard)
        .map(|(_, row)| row)
    {
        if let Err(msg) = validate_scoped_row(m, ids, stems, good, |g| {
            run::run_file_traced(
                root,
                &root.join(&g.path),
                &inputs.pin,
                &mut run::CoreEngine::mutant(m),
            )
        }) {
            panic!("{msg}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(path: &str, cites: &[&str]) -> run::RunResult {
        run::RunResult {
            path: path.to_string(),
            name: Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string(),
            cites: cites.iter().map(|s| (*s).to_string()).collect(),
            seats: 2,
            outcome: run::Outcome::Pass,
            credit: run::Credit::Own,
        }
    }

    fn exp_kill(g: &run::RunResult) -> (run::RunResult, Option<run::Failure>) {
        (
            run::RunResult {
                outcome: run::Outcome::Fail(Vec::new()),
                ..g.clone()
            },
            Some(run::Failure::Expectation),
        )
    }

    #[test]
    fn scoped_rejects_duplicate_stems_and_uncovered_ids() {
        let dup_good = vec![
            pass("scenarios/702/same-stem.scn", &["702.83b"]),
            pass("scenarios/506/same-stem.scn", &["702.83b"]),
        ];
        let dup = validate_scoped_row(
            "DupMutant",
            &["702.83b"],
            &["same-stem"],
            &dup_good,
            exp_kill,
        )
        .expect_err("duplicate stems must be rejected");
        assert!(dup.contains("matches multiple files"), "{dup}");

        let uncovered_good = vec![pass("scenarios/702/only-one.scn", &["702.83a"])];
        let uncov = validate_scoped_row(
            "UncoveredMutant",
            &["702.83a", "702.83b"],
            &["only-one"],
            &uncovered_good,
            exp_kill,
        )
        .expect_err("uncovered CR ids must be rejected");
        assert!(uncov.contains("702.83b"), "{uncov}");

        let covered_good = vec![
            pass("scenarios/702/first.scn", &["702.83b"]),
            pass("scenarios/506/second.scn", &["506.5"]),
        ];
        assert!(
            validate_scoped_row(
                "CoveredMutant",
                &["702.83b", "506.5"],
                &["first", "second"],
                &covered_good,
                exp_kill,
            )
            .is_ok()
        );
    }

    #[test]
    fn exalted_mutants_kill_at_expected_facts() {
        use run::engine::Mutation as M;
        let root = ledger::root().expect("repo root");
        let inputs = ledger::inputs(&root).expect("ledger inputs");

        let lone = root.join("scenarios/702/exalted-pumps-a-lone-attacker.scn");
        let good = run::run_file(&root, &lone, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass);

        let (bad_two, why_two) = run::run_file_traced(
            &root,
            &lone,
            &inputs.pin,
            &mut run::CoreEngine::mutant(M::ExaltedOnTwoAttackers),
        );
        assert_eq!(why_two, Some(run::Failure::Expectation), "{bad_two:?}");
        let run::Outcome::Fail(fails_two) = &bad_two.outcome else {
            panic!("expected Fail, got {:?}", bad_two.outcome);
        };
        // The engine point pends both exalted triggers as the two attack, so
        // the declaration stops at their order before priority.
        assert_eq!(
            fails_two[0].msg,
            "expected Decision(Seat(0), \"priority\", None), engine has p1 trigger-order in attackers",
            "{fails_two:?}"
        );

        let (bad_ign, why_ign) = run::run_file_traced(
            &root,
            &lone,
            &inputs.pin,
            &mut run::CoreEngine::mutant(M::ExaltedIgnored),
        );
        assert_eq!(why_ign, Some(run::Failure::Expectation), "{bad_ign:?}");
        let run::Outcome::Fail(fails_ign) = &bad_ign.outcome else {
            panic!("expected Fail, got {:?}", bad_ign.outcome);
        };
        assert_eq!(
            fails_ign[0].msg,
            "expected Decision(Seat(0), \"trigger-order\", None), engine has p1 priority in attackers",
            "{fails_ign:?}"
        );

        let multi = root.join("scenarios/506/two-declared-attackers-do-not-attack-alone.scn");
        let (bad_multi, why_multi) = run::run_file_traced(
            &root,
            &multi,
            &inputs.pin,
            &mut run::CoreEngine::mutant(M::ExaltedOnTwoAttackers),
        );
        assert_eq!(why_multi, Some(run::Failure::Expectation), "{bad_multi:?}");
        let run::Outcome::Fail(fails_multi) = &bad_multi.outcome else {
            panic!("expected Fail, got {:?}", bad_multi.outcome);
        };
        assert!(
            fails_multi
                .iter()
                .any(|p| p.msg == "expected Events(\"TriggerPend\", 0), engine has 1 TriggerPend"),
            "{fails_multi:?}"
        );
        assert!(
            fails_multi
                .iter()
                .any(|p| p.msg == "expected Events(\"TriggerPend\", 1), engine has 2 TriggerPend"),
            "{fails_multi:?}"
        );
    }

    #[test]
    fn amass_mutants_kill_at_expected_facts() {
        use run::engine::Mutation as M;
        let root = ledger::root().expect("repo root");
        let inputs = ledger::inputs(&root).expect("ledger inputs");
        let cases: &[(&str, &str, &str)] = &[
            (
                "scenarios/701/amass-creates-an-army-then-adds-counters.scn",
                "AmassNoCounters",
                "tokens",
            ),
            (
                "scenarios/701/amass-adds-to-an-army-you-already-control.scn",
                "AmassAlwaysCreates",
                "tokens",
            ),
            (
                "scenarios/701/amass-adds-to-an-army-you-already-control.scn",
                "AmassNoCounters",
                "Counter(\"guard\"",
            ),
            (
                "scenarios/701/amass-ignores-an-opponents-army.scn",
                "AmassCountsOpponentsArmy",
                "tokens",
            ),
            (
                "scenarios/701/amass-ignores-an-opponents-army.scn",
                "AmassNoCounters",
                "tokens",
            ),
            (
                "scenarios/701/amass-chooses-among-armies-you-control.scn",
                "AmassAlwaysCreates",
                "tokens",
            ),
            (
                "scenarios/701/amass-chooses-among-armies-you-control.scn",
                "AmassNoCounters",
                "Counter(\"second\"",
            ),
        ];
        for &(rel, name, needle) in cases {
            let m = M::by_name(name).unwrap_or_else(|| panic!("unknown mutant {name}"));
            let path = root.join(rel);
            let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
            assert_eq!(good.outcome, run::Outcome::Pass, "{rel}");
            let (bad, why) =
                run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
            assert_eq!(
                why,
                Some(run::Failure::Expectation),
                "{rel} on {m}: {bad:?}"
            );
            let run::Outcome::Fail(fails) = &bad.outcome else {
                panic!("{rel} on {m}: expected Fail, got {:?}", bad.outcome);
            };
            assert!(
                fails.iter().any(|f| f.msg.contains(needle)),
                "{rel} on {m}: expected {needle:?} in {fails:?}"
            );
        }
    }

    /// CR 109.2, 701.47a, 702.73a: real amass counts only Army creatures on
    /// the battlefield, ignoring a bounced changeling in hand; omitting the
    /// battlefield zone filter poses an illegal choice and fails at `[expect]`.
    #[test]
    fn real_amass_ignores_off_battlefield_army_and_mutant_fails_at_expect() {
        use run::engine::Mutation as M;
        let root = ledger::root().expect("repo root");
        let inputs = ledger::inputs(&root).expect("ledger inputs");
        let rel = "scenarios/701/a-real-amass-ignores-an-army-off-the-battlefield.scn";
        let path = root.join(rel);
        let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{rel}: {good:?}");
        let m = M::by_name("AmassCountsOffBattlefield").expect("AmassCountsOffBattlefield");
        let (bad, why) =
            run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(
            why,
            Some(run::Failure::Expectation),
            "{rel} on {m}: {bad:?}"
        );
        let run::Outcome::Fail(fails) = &bad.outcome else {
            panic!("{rel} on {m}: expected Fail, got {:?}", bad.outcome);
        };
        assert!(
            fails.iter().any(|f| f.msg.contains("Decision")),
            "{rel} on {m}: expected Decision mismatch in {fails:?}"
        );
    }

    /// `SingleEventGroupDropped` kills the three single-event group reads at
    /// the fact the group feeds (CR 603.2): no counter on the entering
    /// creature, no life for the departed one, no life for the entering one.
    #[test]
    fn single_event_group_dropped_kills_the_one_member_read() {
        use run::engine::Mutation as M;
        let root = ledger::root().expect("repo root");
        let inputs = ledger::inputs(&root).expect("ledger inputs");
        let cases: &[(&str, &str)] = &[
            (
                "scenarios/603/a-single-enters-trigger-acts-on-that-creature.scn",
                "engine has 0 +1/+1",
            ),
            (
                "scenarios/603/a-single-dies-trigger-reads-its-held-image.scn",
                "Life(Seat(0), 25)",
            ),
            (
                "scenarios/608/a-trigger-reads-the-entering-creatures-toughness.scn",
                "Life(Seat(0), 44)",
            ),
        ];
        for &(rel, needle) in cases {
            let path = root.join(rel);
            let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
            assert_eq!(good.outcome, run::Outcome::Pass, "{rel}");
            let (bad, why) = run::run_file_traced(
                &root,
                &path,
                &inputs.pin,
                &mut run::CoreEngine::mutant(M::SingleEventGroupDropped),
            );
            assert_eq!(why, Some(run::Failure::Expectation), "{rel}: {bad:?}");
            let run::Outcome::Fail(fails) = &bad.outcome else {
                panic!("{rel}: expected Fail, got {:?}", bad.outcome);
            };
            assert!(
                fails.iter().any(|f| f.msg.contains(needle)),
                "{rel}: expected {needle:?} in {fails:?}"
            );
        }
    }

    /// The three "can't attack or block unless ..." wrong engines each kill
    /// the scenario written for them at its `[expect]` fact (CR 508.1c,
    /// 509.1b): the dropped condition leaves a plain restriction, the raised
    /// threshold never lifts, and the flag turned off leaves nothing that
    /// restricts at all.
    #[test]
    fn unless_mutants_kill_at_expected_facts() {
        use run::engine::Mutation as M;
        let root = ledger::root().expect("repo root");
        let inputs = ledger::inputs(&root).expect("ledger inputs");
        let cases: &[(&str, &str, &str)] = &[
            (
                "scenarios/508/a-restriction-with-an-unless-lifts-with-a-big-creature.scn",
                "UnlessDropped",
                "offered false",
            ),
            (
                "scenarios/508/a-restriction-with-an-unless-lifts-with-a-big-creature.scn",
                "UnlessThresholdOffByOne",
                "offered false",
            ),
            (
                "scenarios/508/a-restriction-with-an-unless-reads-current-power.scn",
                "UnlessThresholdOffByOne",
                "offered false",
            ),
            (
                "scenarios/508/a-restriction-with-an-unless-holds-without-a-big-creature.scn",
                "UnlessFlagOff",
                "offered true",
            ),
            (
                "scenarios/509/a-block-restriction-with-an-unless-reads-current-power.scn",
                "UnlessFlagOff",
                "offered true",
            ),
        ];
        for &(rel, name, needle) in cases {
            let m = M::by_name(name).unwrap_or_else(|| panic!("unknown mutant {name}"));
            let path = root.join(rel);
            let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
            assert_eq!(good.outcome, run::Outcome::Pass, "{rel}");
            let (bad, why) =
                run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
            assert_eq!(
                why,
                Some(run::Failure::Expectation),
                "{rel} on {m}: {bad:?}"
            );
            let run::Outcome::Fail(fails) = &bad.outcome else {
                panic!("{rel} on {m}: expected Fail, got {:?}", bad.outcome);
            };
            assert!(
                fails.iter().any(|f| f.msg.contains(needle)),
                "{rel} on {m}: expected {needle:?} in {fails:?}"
            );
        }
    }

    #[test]
    fn incubate_mutants_kill_at_expected_facts() {
        use run::engine::Mutation as M;
        let root = ledger::root().expect("repo root");
        let inputs = ledger::inputs(&root).expect("ledger inputs");
        let rel = "scenarios/701/incubate-creates-an-incubator-with-counters.scn";
        let path = root.join(rel);
        let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{rel}");
        let cases: &[(&str, &str)] = &[
            ("KindTypesLost", "tokens"),
            ("KindEffectsLost", "back-face-up"),
            ("IncubateNoCounters", "Counter(\"egg\""),
            ("IncubatorTransformLost", "back-face-up"),
            ("IncubatorAtSorcerySpeed", "Offered"),
        ];
        for &(name, needle) in cases {
            let m = M::by_name(name).unwrap_or_else(|| panic!("unknown mutant {name}"));
            let (bad, why) =
                run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
            assert_eq!(
                why,
                Some(run::Failure::Expectation),
                "{rel} on {m}: {bad:?}"
            );
            let run::Outcome::Fail(fails) = &bad.outcome else {
                panic!("{rel} on {m}: expected Fail, got {:?}", bad.outcome);
            };
            assert!(
                fails.iter().any(|f| f.msg.contains(needle)),
                "{rel} on {m}: expected {needle:?} in {fails:?}"
            );
        }
    }

    /// CR 608.2d: with the choice never posed, the controller is not asked.
    #[test]
    fn choose_one_always_first_fails_at_the_decision() {
        use run::engine::Mutation as M;
        let root = ledger::root().expect("repo root");
        let inputs = ledger::inputs(&root).expect("ledger inputs");
        let f = root.join("scenarios/608/choose-one-of-two-on-resolution.scn");
        let good = run::run_file(&root, &f, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass);
        let (bad, why) = run::run_file_traced(
            &root,
            &f,
            &inputs.pin,
            &mut run::CoreEngine::mutant(M::ChooseOneAlwaysFirst),
        );
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
        let run::Outcome::Fail(fails) = &bad.outcome else {
            panic!("expected Fail, got {:?}", bad.outcome);
        };
        assert!(fails[0].msg.contains("Decision"), "{fails:?}");
    }
}
