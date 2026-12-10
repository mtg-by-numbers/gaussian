//! The spell-entry, filter-patch and indestructible mutation checks, split out of
//! `tests/corpus.rs`.

use super::*;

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
