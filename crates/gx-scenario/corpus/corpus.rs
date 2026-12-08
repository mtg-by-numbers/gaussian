//! Every scenario in the repo parses and dry-runs, every scenario runs on
//! gaussian's `CoreEngine` with no failure, and the ledger built from the
//! gaussian results shows `follows` for the ids those scenarios prove
//! (docs/hld/16-scenarios.md, "gaussian implements `Engine`"). Bazel declares
//! the inputs as data; Cargo finds them from CARGO_MANIFEST_DIR.

gx_alloc::install!();

use std::path::PathBuf;
use std::sync::OnceLock;

use gx_scenario::{ledger, run};

mod entry_choice;
mod scoped;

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
    assert!(cited.dry >= 1);
    let tsv = ledger::tsv(&rows);
    assert_eq!(tsv.lines().count(), rows.len() + 1);
}

/// Runs the whole corpus on the clean core engine once per process.
fn clean_corpus() -> &'static (PathBuf, ledger::Inputs, Vec<run::RunResult>) {
    static CLEAN: OnceLock<(PathBuf, ledger::Inputs, Vec<run::RunResult>)> = OnceLock::new();
    CLEAN.get_or_init(|| {
        let root = ledger::root().expect("repo root");
        let inputs = ledger::inputs(&root).expect("ledger inputs");
        let results = run::files(&root)
            .iter()
            .map(|p| run::run_file(&root, p, &inputs.pin, &mut run::CoreEngine::new()))
            .collect();
        (root, inputs, results)
    })
}

/// Every scenario passes on gaussian or stops at a statement it cannot run
/// yet (not-impl), never fails; every id a passing scenario proves (a
/// mutation naming it makes the scenario fail on an `[expect]` fact,
/// #807) follows, unless it is multiplayer and no four-seat
/// scenario passes it, it is unobservable (`scenarios/unobservable.txt`),
/// or it is a bare title with a subrule that is not `follows`, `n/a` or
/// `deferred`; and no other id follows. The expected outcomes come from
/// the scenarios themselves.
#[test]
fn the_corpus_runs_on_the_core_engine() {
    let (root, inputs, raw) = clean_corpus();
    for r in raw {
        assert!(
            matches!(r.outcome, run::Outcome::Pass | run::Outcome::NotImpl(_)),
            "{}: {:?}",
            r.path,
            r.outcome
        );
    }
    let results = run::prove(root, &inputs.pin, raw.clone());
    for r in &results {
        assert!(
            matches!(r.outcome, run::Outcome::Pass | run::Outcome::NotImpl(_)),
            "{}: {:?}",
            r.path,
            r.outcome
        );
    }
    assert!(
        results.iter().any(|r| r.outcome == run::Outcome::Pass),
        "no scenario passes on gaussian"
    );
    let rows = ledger::derive_with(
        &inputs.pin,
        &inputs.homes,
        &inputs.multi,
        &inputs.unobservable,
        &results,
    );
    // The follows set, computed here from the raw results and the mutants
    // directly, never from `prove`'s split (F36: the old check read back
    // what `prove` wrote, so an unproven citation could never fail it).
    let mut proven: Vec<(String, u8)> = Vec::new();
    for r in raw.iter().filter(|r| r.outcome == run::Outcome::Pass) {
        let stem = std::path::Path::new(&r.path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&r.name);
        for (m, ids) in run::engine::Mutation::all() {
            let hit: Vec<&String> = r
                .cites
                .iter()
                .filter(|c| ids.contains(&c.as_str()))
                .collect();
            if hit.is_empty() {
                continue;
            }
            let (_, why) = run::run_file_traced(
                root,
                &root.join(&r.path),
                &inputs.pin,
                &mut run::CoreEngine::mutant(m),
            );
            if why == Some(run::Failure::Expectation) {
                proven.extend(hit.into_iter().map(|c| (c.clone(), r.seats)));
            }
        }
        for (m, ids, stems) in run::engine::Mutation::scoped() {
            if !stems.contains(&stem) {
                continue;
            }
            let hit: Vec<&String> = r
                .cites
                .iter()
                .filter(|c| ids.contains(&c.as_str()))
                .collect();
            if hit.is_empty() {
                continue;
            }
            let (_, why) = run::run_file_traced(
                root,
                &root.join(&r.path),
                &inputs.pin,
                &mut run::CoreEngine::mutant(m),
            );
            if why == Some(run::Failure::Expectation) {
                proven.extend(hit.into_iter().map(|c| (c.clone(), r.seats)));
            }
        }
    }
    let failing: Vec<&String> = raw
        .iter()
        .filter(|r| {
            !matches!(
                r.outcome,
                run::Outcome::Pass | run::Outcome::NotImpl(_) | run::Outcome::Dry
            )
        })
        .flat_map(|r| &r.cites)
        .collect();
    let mut want: Vec<&str> = proven
        .iter()
        .filter(|(id, _)| !failing.contains(&id))
        .filter(|(id, _)| {
            !inputs.multi.covers(id) || proven.iter().any(|(j, s)| j == id && *s >= 4)
        })
        .filter(|(id, _)| inputs.unobservable.reason(id).is_none())
        .map(|(id, _)| id.as_str())
        .collect();
    want.sort_unstable();
    want.dedup();
    // A bare title keeps `follows` only when each subrule follows or reads
    // `n/a` or `deferred` (#807).
    let quiet = |c: &str| {
        rows.iter()
            .any(|r| r.id == c && matches!(r.status, ledger::Status::NA | ledger::Status::Deferred))
    };
    let whole = want.clone();
    want.retain(|id| {
        ledger::subrules(&inputs.pin, id)
            .iter()
            .all(|c| whole.contains(c) || quiet(c))
    });
    let mut got: Vec<&str> = rows
        .iter()
        .filter(|r| r.status == ledger::Status::Follows)
        .map(|r| r.id.as_str())
        .collect();
    got.sort_unstable();
    assert_eq!(
        got, want,
        "the ledger's follows set is the mutation-proven set"
    );
}

/// The mutation check (AUDIT-w3 W3-7): on
/// each deliberately wrong engine, every scenario that passes on gaussian and
/// cites a rule the mutation breaks must fail, and at least one such
/// scenario exists. One run of the whole corpus per mutation took about
/// 134 s as one test, over the 1-minute test budget, so the mutations are
/// dealt round-robin into [`SHARDS`] tests (`mutation_shard_N`), each over
/// its own disjoint part; together they cover every mutation.
fn mutation_shard(shard: usize) {
    let (root, inputs, good) = clean_corpus();
    for (m, ids) in run::engine::Mutation::all()
        .enumerate()
        .filter(|(i, _)| i % SHARDS == shard)
        .map(|(_, row)| row)
    {
        let mut claims = 0;
        let mut survivors = Vec::new();
        for g in good {
            let claims_rule = g.cites.iter().any(|c| ids.contains(&c.as_str()));
            if g.outcome != run::Outcome::Pass || !claims_rule {
                continue;
            }
            claims += 1;
            let b = run::run_file(
                root,
                &root.join(&g.path),
                &inputs.pin,
                &mut run::CoreEngine::mutant(m),
            );
            if !matches!(b.outcome, run::Outcome::Fail(_)) {
                survivors.push(g.path.clone());
            }
        }
        assert!(claims > 0, "{m:?}: no passing scenario claims {ids:?}");
        assert!(survivors.is_empty(), "{m:?} survives {survivors:?}");
    }
    scoped::check_scoped_shard(root, inputs, good, shard, SHARDS);
}

/// One `#[test]` per mutation shard; the indices must run 0.. in order, so
/// no mutation falls between shards.
macro_rules! shards {
    ($($name:ident = $i:expr),* $(,)?) => {
        const SHARDS: usize = [$($i),*].len();
        const _: () = {
            let all = [$($i),*];
            let mut k = 0;
            while k < all.len() {
                assert!(all[k] == k, "shard indices run 0, 1, 2, ...");
                k += 1;
            }
        };
        $(
            #[test]
            fn $name() {
                mutation_shard($i);
            }
        )*
    };
}

shards! {
    mutation_shard_0 = 0,
    mutation_shard_1 = 1,
    mutation_shard_2 = 2,
    mutation_shard_3 = 3,
    mutation_shard_4 = 4,
    mutation_shard_5 = 5,
    mutation_shard_6 = 6,
    mutation_shard_7 = 7,
}

/// The cast, activation and replacement mutations kill their scenarios at
/// a fact the rule fixes, not by a refusal the wrong engine happens to
/// meet: each named scenario fails on its mutation with the message given
/// (CR 601.2b, 601.2d, 601.2f, 605.1a, 605.3a, 117.3, 117.3a, 117.3b,
/// 117.3c, 608.2b, 608.2c, 614.5, 616.1f, 800.4, 800.4k, 903.4f).
#[test]
fn the_cast_mutations_fail_at_the_fact_they_break() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases: [(M, &str, &str); 22] = [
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
            M::ShieldChoiceIgnored,
            "615/owner624-a-once-shield-takes-the-chosen-source.scn",
            "Life",
        ),
        (
            M::ShieldNeverOnce,
            "615/owner624-a-once-shield-serves-one-source-of-a-batch.scn",
            "Decision",
        ),
        (
            M::AskedFromWrongSeat,
            "616/owner624-replacement-choices-are-asked-in-apnap-order.scn",
            "Decision",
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
        (
            M::StepPassesPriority,
            "117/priority-walks-the-table-in-turn-order.scn",
            "Decision",
        ),
        (
            M::PassSkipsSeat,
            "117/priority-walks-the-table-in-turn-order.scn",
            "Decision",
        ),
        (
            M::ChoiceStaysWithLeaver,
            "800/a-choice-outlives-its-decider.scn",
            "Decision",
        ),
        (
            M::IdentityLifeIsFixed,
            "903/pay-life-equal-to-identity-colours.scn",
            "Life",
        ),
        (
            M::IdentityLifeIsFixed,
            "903/pay-life-identity-unpayable-without-commander.scn",
            "Offer",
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

/// The damage division mutation (an engine that divides a blocked
/// attacker's damage itself, CR 510.1c, 702.19b) kills each division
/// scenario at the fact the chosen division fixes, not by a refusal.
#[test]
fn the_damage_division_mutation_fails_at_the_division() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases: [(&str, &str); 4] = [
        ("510/blocked-attackers-divide-as-chosen.scn", "Zone"),
        (
            "702/trample-puts-more-than-lethal-on-its-blocker.scn",
            "Life",
        ),
        (
            "702/trample-excess-goes-to-the-attacked-planeswalker.scn",
            "Counter",
        ),
        ("702/trample-deathtouch-assigns-one.scn", "Life"),
    ];
    for (file, want) in cases {
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}");
        let m = M::DamageAutoDivided;
        let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        let msg = format!("{:?}", r.outcome);
        assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{file}: {msg}");
        assert!(msg.contains(want), "{file}: {msg}");
    }
}

/// #839: `AbilitySourceLkiDropped` kills the sacrificed lifelink (CR 702.15c)
/// and deathtouch (CR 702.2e) scenarios on their `[expect]` facts: p1 stays at
/// 20 life without lifelink LKI, and the 4/4 giant stays on the battlefield
/// with 1 marked damage without deathtouch LKI.
#[test]
fn ability_source_lki_dropped_fails_lifelink_and_deathtouch_at_expect() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");

    let lifelink = root.join("scenarios/702/a-sacrificed-lifelink-source-still-gains-life.scn");
    let good = run::run_file(&root, &lifelink, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(good.outcome, run::Outcome::Pass);
    let mut bad_e = run::CoreEngine::mutant(M::AbilitySourceLkiDropped);
    let (bad, why) = run::run_file_traced(&root, &lifelink, &inputs.pin, &mut bad_e);
    assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    let msg = format!("{:?}", bad.outcome);
    assert!(msg.contains("Life") && msg.contains("20"), "{msg}");

    let deathtouch = root.join("scenarios/702/a-sacrificed-deathtouch-source-still-destroys.scn");
    let good = run::run_file(&root, &deathtouch, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(good.outcome, run::Outcome::Pass);
    let mut bad_e = run::CoreEngine::mutant(M::AbilitySourceLkiDropped);
    let (bad, why) = run::run_file_traced(&root, &deathtouch, &inputs.pin, &mut bad_e);
    assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    let msg = format!("{:?}", bad.outcome);
    assert!(msg.contains("Zone") && msg.contains("Battlefield"), "{msg}");
    let giant_dmg = bad_e.inspect(|r, _| r.slots.iter().map(|s| s.damage).max().unwrap_or(0));
    assert_eq!(giant_dmg, Some(1), "giant survives with 1 marked damage");
}

/// #839: `LkiKeywordsDropped` kills the departed event-group member lifelink
/// (CR 702.15c) and deathtouch (CR 702.2e) scenarios on their `[expect]` facts:
/// damage is still dealt, and only the keyword effect is lost.
#[test]
fn lki_keywords_dropped_fails_departed_member_lifelink_and_deathtouch_at_expect() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");

    let lifelink =
        root.join("scenarios/702/a-dying-creature-deals-damage-with-its-last-known-lifelink.scn");
    let good = run::run_file(&root, &lifelink, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(good.outcome, run::Outcome::Pass);
    let mut bad_e = run::CoreEngine::mutant(M::LkiKeywordsDropped);
    let (bad, why) = run::run_file_traced(&root, &lifelink, &inputs.pin, &mut bad_e);
    assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    let msg = format!("{:?}", bad.outcome);
    assert!(msg.contains("Life") && msg.contains("20"), "{msg}");
    let p1_life = bad_e.inspect(|r, _| r.seats[0].life);
    assert_eq!(p1_life, Some(18), "damage is still dealt to p1");

    let deathtouch =
        root.join("scenarios/702/a-dying-deathtouch-creature-destroys-what-it-damages.scn");
    let good = run::run_file(&root, &deathtouch, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(good.outcome, run::Outcome::Pass);
    let mut bad_e = run::CoreEngine::mutant(M::LkiKeywordsDropped);
    let (bad, why) = run::run_file_traced(&root, &deathtouch, &inputs.pin, &mut bad_e);
    assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    let msg = format!("{:?}", bad.outcome);
    assert!(msg.contains("Zone") && msg.contains("Battlefield"), "{msg}");
    let giant_dmg = bad_e.inspect(|r, _| r.slots.iter().map(|s| s.damage).max().unwrap_or(0));
    assert_eq!(giant_dmg, Some(1), "giant survives with 1 marked damage");
}

/// `EntryReadsTheOldFace` kills all three CR 614.12 scenarios at their
/// `now-counter` `[expect]` facts (not by a refusal): the exiled face-down
/// walker and battle lose their entry counters (0), and the manifested
/// walker keeps its front face's printed loyalty counters (4).
#[test]
fn entry_reads_the_old_face_fails_614_12_scenarios_at_expect() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases = [
        (
            "scenarios/614/a-face-down-exiled-walker-enters-face-up-with-loyalty.scn",
            29u32,
            "expected Ext(ExtFact { group: \"cr2_objects\", word: \"now-counter\", args: [Handle(\"w\"), Word(\"loyalty\"), Int(3)] }), engine has 0 loyalty",
        ),
        (
            "scenarios/614/a-face-down-exiled-battle-enters-face-up-with-defense.scn",
            29u32,
            "expected Ext(ExtFact { group: \"cr2_objects\", word: \"now-counter\", args: [Handle(\"b\"), Word(\"defense\"), Int(4)] }), engine has 0 defense",
        ),
        (
            "scenarios/708/a-manifested-card-ignores-its-front-face-entry.scn",
            32u32,
            "expected Ext(ExtFact { group: \"cr2_objects\", word: \"now-counter\", args: [Handle(\"seer\"), Word(\"loyalty\"), Int(0)] }), engine has 4 loyalty",
        ),
    ];
    for (rel, line, want) in cases {
        let path = root.join(rel);
        let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{rel}");
        let (bad, why) = run::run_file_traced(
            &root,
            &path,
            &inputs.pin,
            &mut run::CoreEngine::mutant(M::EntryReadsTheOldFace),
        );
        assert_eq!(why, Some(run::Failure::Expectation), "{rel}: {bad:?}");
        let run::Outcome::Fail(fails) = &bad.outcome else {
            panic!("{rel}: expected Fail, got {:?}", bad.outcome);
        };
        assert_eq!(fails.len(), 1, "{rel}: expected one failure, got {fails:?}");
        assert_eq!(fails[0].line, line, "{rel}: {fails:?}");
        assert_eq!(fails[0].msg, want, "{rel}");
    }
}

/// `EntryGrantsIgnored` kills `other-angels-enter-with-a-counter-per-angel`
/// (CR 614.1c) at case (a)'s `counter @angel1 +1/+1 1` expectation (0 counters).
#[test]
fn entry_grants_ignored_fails_at_case_a_expectation() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let path = root.join("scenarios/614/other-angels-enter-with-a-counter-per-angel.scn");
    let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(good.outcome, run::Outcome::Pass);
    let (bad, why) = run::run_file_traced(
        &root,
        &path,
        &inputs.pin,
        &mut run::CoreEngine::mutant(M::EntryGrantsIgnored),
    );
    assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    let run::Outcome::Fail(fails) = &bad.outcome else {
        panic!("expected Fail, got {:?}", bad.outcome);
    };
    assert!(
        fails
            .iter()
            .any(|f| f.msg.contains("Counter(\"angel1\", \"+1/+1\", 1)")
                && f.msg.contains("0 +1/+1")),
        "{fails:?}"
    );
}

/// `DepartedLifeMoves` kills `a-departed-seat-gains-no-life` (CR 800.4i) at
/// the direct `GAIN_LIFE` block's `life p2 40` expectation (p2 goes to 43),
/// and leaves `a-choice-outlives-its-decider` untouched.
#[test]
fn departed_life_moves_fails_at_life_expectation() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");

    let life = root.join("scenarios/800/a-departed-seat-gains-no-life.scn");
    let good = run::run_file(&root, &life, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(good.outcome, run::Outcome::Pass);
    let (bad, why) = run::run_file_traced(
        &root,
        &life,
        &inputs.pin,
        &mut run::CoreEngine::mutant(M::DepartedLifeMoves),
    );
    assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    let run::Outcome::Fail(problems) = &bad.outcome else {
        panic!("expected failure, got {:?}", bad.outcome);
    };
    assert_eq!(problems[0].line, 43, "{problems:?}");
    assert_eq!(
        problems[0].msg, "expected Life(Seat(1), 40), engine has life 43",
        "{problems:?}"
    );
    assert_eq!(problems[1].line, 44, "{problems:?}");
    assert_eq!(
        problems[1].msg, "expected Events(\"GainLife\", 0), engine has 1 GainLife",
        "{problems:?}"
    );

    let choice = root.join("scenarios/800/a-choice-outlives-its-decider.scn");
    let untouched = run::run_file(
        &root,
        &choice,
        &inputs.pin,
        &mut run::CoreEngine::mutant(M::DepartedLifeMoves),
    );
    assert_eq!(untouched.outcome, run::Outcome::Pass);
}

/// #1110: `UntapBeforePhaseIn` kills `a-permanent-phases-in-and-untaps-in-the-same-step`
/// (CR 703.4a) at the `untapped @idol` expectation after the untap step (line 34),
/// not on the pre-untap expectations.
#[test]
fn untap_before_phase_in_fails_703_4a_at_untapped_expectation() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let path = root.join("scenarios/703/a-permanent-phases-in-and-untaps-in-the-same-step.scn");
    let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(good.outcome, run::Outcome::Pass);
    let (bad, why) = run::run_file_traced(
        &root,
        &path,
        &inputs.pin,
        &mut run::CoreEngine::mutant(M::UntapBeforePhaseIn),
    );
    assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    let run::Outcome::Fail(problems) = &bad.outcome else {
        panic!("expected failure, got {:?}", bad.outcome);
    };
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].line, 34, "{problems:?}");
    assert_eq!(
        problems[0].msg, "expected Untapped(\"idol\"), engine has tapped true",
        "{problems:?}"
    );
}

/// CR 400.4a: `SpellTypesUnread` lets an instant card move from a hand onto
/// the battlefield, the first expectation of the any-zone scenario (line 29).
#[test]
fn spell_types_unread_kills_the_any_zone_entry_scenario() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let rel =
        "scenarios/400/an-instant-or-sorcery-card-from-any-zone-cannot-enter-the-battlefield.scn";
    let path = root.join(rel);
    let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(good.outcome, run::Outcome::Pass, "{rel}");
    let (bad, why) = run::run_file_traced(
        &root,
        &path,
        &inputs.pin,
        &mut run::CoreEngine::mutant(M::SpellTypesUnread),
    );
    assert_eq!(why, Some(run::Failure::Expectation), "{rel}: {bad:?}");
    let run::Outcome::Fail(fails) = &bad.outcome else {
        panic!("{rel}: expected Fail, got {:?}", bad.outcome);
    };
    assert_eq!(fails[0].line, 29, "{rel}: {fails:?}");
    assert_eq!(
        fails[0].msg, "expected Zone(\"bolt\", Hand), engine has zone Some(Battlefield)",
        "{rel}: {fails:?}"
    );
}

/// #1105: `SpellTypesUnread` kills the 304.4 and 307.4 scenarios at the `MOVE`
/// expectation (line 26), and `SpellCopyTokenCreates` kills both at the token
/// expectation (line 33).
#[test]
fn spell_entry_mutants_fail_move_and_token_parts() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases = [
        (
            "scenarios/304/an-instant-cannot-enter-the-battlefield.scn",
            "expected Zone(\"bolt\", Graveyard), engine has zone Some(Battlefield)",
        ),
        (
            "scenarios/307/a-sorcery-cannot-enter-the-battlefield.scn",
            "expected Zone(\"summons\", Graveyard), engine has zone Some(Battlefield)",
        ),
    ];
    for (rel, move_msg) in cases {
        let path = root.join(rel);
        let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{rel}");
        let (bad_move, why) = run::run_file_traced(
            &root,
            &path,
            &inputs.pin,
            &mut run::CoreEngine::mutant(M::SpellTypesUnread),
        );
        assert_eq!(why, Some(run::Failure::Expectation), "{rel}: {bad_move:?}");
        let run::Outcome::Fail(fails) = &bad_move.outcome else {
            panic!("{rel}: expected Fail, got {:?}", bad_move.outcome);
        };
        assert_eq!(fails[0].line, 26, "{rel}: {fails:?}");
        assert_eq!(fails[0].msg, move_msg, "{rel}: {fails:?}");

        let (bad_tok, why) = run::run_file_traced(
            &root,
            &path,
            &inputs.pin,
            &mut run::CoreEngine::mutant(M::SpellCopyTokenCreates),
        );
        assert_eq!(why, Some(run::Failure::Expectation), "{rel}: {bad_tok:?}");
        let run::Outcome::Fail(fails) = &bad_tok.outcome else {
            panic!("{rel}: expected Fail, got {:?}", bad_tok.outcome);
        };
        assert_eq!(fails[0].line, 33, "{rel}: {fails:?}");
    }
}

/// M1D-1b: `FilterPatchIgnored` (CR 109.5) drops `opponent-controls` from
/// `Grave Levy`'s filter, so p1 gets a candidate and is asked to choose first,
/// failing `each-opponent-sacrifices-a-creature` at `decision p2 choose`.
#[test]
fn filter_patch_ignored_fails_each_opponent_sacrifices_at_decision_p2() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let path = root.join("scenarios/701/each-opponent-sacrifices-a-creature.scn");
    let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(good.outcome, run::Outcome::Pass);
    let (bad, why) = run::run_file_traced(
        &root,
        &path,
        &inputs.pin,
        &mut run::CoreEngine::mutant(M::FilterPatchIgnored),
    );
    assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    let run::Outcome::Fail(fails) = &bad.outcome else {
        panic!("expected Fail, got {:?}", bad.outcome);
    };
    assert_eq!(fails[0].line, 53, "{fails:?}");
    assert_eq!(
        fails[0].msg, "expected Decision(Seat(1), \"choose\", None), engine has p1 choose in main1",
        "{fails:?}"
    );
}

/// M1D-1a: `NoIndestructible` kills `a-destroy-set-spares-an-indestructible-member`
/// (CR 702.12b) at the `zone @post battlefield` expectation.
#[test]
fn no_indestructible_fails_destroy_set_at_post_zone() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let path = root.join("scenarios/702/a-destroy-set-spares-an-indestructible-member.scn");
    let mut eng = run::CoreEngine::mutant(run::engine::Mutation::NoIndestructible);
    let (bad, why) = run::run_file_traced(&root, &path, &inputs.pin, &mut eng);
    assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    let run::Outcome::Fail(fails) = &bad.outcome else {
        panic!("expected Fail, got {:?}", bad.outcome);
    };
    assert_eq!(
        fails[0].msg,
        "expected Zone(\"post\", Battlefield), engine has zone Some(Graveyard)"
    );
}
