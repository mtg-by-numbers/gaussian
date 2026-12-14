//! Oracle faces (docs/hld/16-scenarios.md, "Oracle faces"): a `def` that is
//! a real card by Oracle id, lowered and compiled by the real producer. Needs
//! the pinned release (`.cards/oracle-grammar`): without it the tests that
//! build a card print why and pass, unless `GX_ORACLE_REQUIRE` asks for it.

gx_alloc::install!();

use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_oracle::vizier::Code;
use gx_scenario::dsl;
use gx_scenario::ledger::{self, Pin};
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine, Outcome};
use gx_scenario::vizier;

/// A vanilla 7/6 creature of the release (no abilities, one type).
const PLAIN: &str = "009a8e38-74d0-4b4a-b8ca-62c9f3183531";

fn pin() -> Pin {
    Pin::parse("613.1\n")
}

fn scn(defs: &str, expect: &str) -> String {
    format!(
        "scenario t\ncites 613.1\nsource cr-rule 613.1\nseats 4\n{defs}\n[setup]\n\
         card p1 battlefield \"Plain Bear\" as @b\n\
         card p1 library \"Filler Card\" x 5\ncard p2 library \"Filler Card\" x 5\n\
         card p3 library \"Filler Card\" x 5\ncard p4 library \"Filler Card\" x 5\n\
         turn p1 main1\npriority p1\n\n[expect]\n{expect}\n"
    )
}

fn outcome_with(text: &str, mutation: Mutation) -> Outcome {
    let sc = dsl::parse(text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    run::run(&sc, &pin(), &mut CoreEngine::mutant(mutation))
}

fn outcome(text: &str) -> Outcome {
    outcome_with(text, Mutation::None)
}

/// Whether the release is here; else prints why the caller returns.
fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("oracle_face: no .cards/oracle-grammar; skipped");
    false
}

#[test]
fn a_real_card_is_played_by_oracle_id() {
    if !have_release() {
        return;
    }
    let defs = format!("def \"Plain Bear\" oracle {PLAIN}");
    let ok = scn(&defs, "power @b 7\ntoughness @b 6");
    assert_eq!(outcome(&ok), Outcome::Pass);
    // The card brings its own characteristics: the blank face's would pass this.
    let wrong = scn(&defs, "power @b 2");
    assert!(
        matches!(outcome(&wrong), Outcome::Fail(_)),
        "a 7/6 is not 2"
    );
}

#[test]
fn an_unknown_oracle_id_is_refused() {
    if !have_release() {
        return;
    }
    let defs = "def \"Plain Bear\" oracle 00000000-0000-0000-0000-000000000000";
    match outcome(&scn(defs, "power @b 2")) {
        Outcome::Fail(p) | Outcome::Invalid(p) => {
            assert!(
                p.iter()
                    .any(|p| p.msg.contains("not in the card-data release")),
                "{p:?}"
            );
        }
        other => panic!("{other:?}"),
    }
}

fn vizier_case(id: &str) -> String {
    format!(
        "compliance = 5;\nid = \"oracle-refusal\";\n\
         state {{ card oracle \"{id}\" as $c {{ owner = A; zone = battlefield; }} }}\n\
         actions {{ A pass priority; }}\n"
    )
}

#[test]
fn missing_oracle_ids_separate_unknown_outside_pool_and_not_lowered() {
    let Some(dir) = ogram::default_dir() else {
        eprintln!("oracle_face: no .cards/oracle-grammar; skipped");
        return;
    };
    assert!(
        vizier::run(&vizier_case(PLAIN)).is_ok(),
        "sanity check: a lowered card runs through vizier"
    );
    let rel = Release::open(&dir).expect("open release");
    let index = Index::open(&rel).expect("open index");
    let legalities = rel.legalities_shared().expect("legalities");
    let pool = rel.pool_shared().expect("pool");

    let unknown = "00000000-0000-0000-0000-000000000000";
    assert!(!legalities.contains_key(unknown));
    let outside_pool = legalities
        .keys()
        .find(|id| !pool.contains(id.as_str()))
        .expect("snapshot has an id outside the census pool");
    let not_lowered = pool
        .iter()
        .find(|id| index.position(id.as_str()).is_none())
        .expect("pool has an id that did not lower");

    let cases = [
        (
            unknown,
            "not in the card-data release",
            "setup:unknown-oracle-id",
        ),
        (
            outside_pool.as_str(),
            "outside the census pool",
            "setup:outside-pool",
        ),
        (not_lowered.as_str(), "not lowered", "setup:refused"),
    ];
    for (id, want_msg, want_kind) in cases {
        let want_full = format!("oracle id {id}: {want_msg}");
        let defs = format!("def \"Plain Bear\" oracle {id}");
        match outcome(&scn(&defs, "power @b 2")) {
            Outcome::Fail(p) => {
                assert!(
                    p.iter().any(|p| p.msg.contains(&want_full)),
                    "id={id} want {want_full:?}, got {p:?}"
                );
            }
            other => panic!("id={id}: {other:?}"),
        }
        let err = vizier::run(&vizier_case(id)).expect_err("must refuse");
        assert_eq!(err.code, Code::Unsupported, "id={id}: {err:?}");
        assert_eq!(err.kind, want_kind, "id={id}: {err:?}");
        assert!(
            err.detail.contains(&want_full),
            "id={id} want {want_full:?}, got {err:?}"
        );
    }
}

#[test]
fn an_oracle_def_takes_no_other_word() {
    let text = scn(
        &format!("def \"Plain Bear\" oracle {PLAIN} creature"),
        "power @b 7",
    );
    let Err(p) = dsl::parse(&text) else {
        panic!("an oracle def with a type parsed");
    };
    assert!(p.msg.contains("oracle takes no other word"), "{p:?}");
}

#[test]
fn oracle_defs_are_all_or_nothing() {
    let defs = format!("def \"Plain Bear\" oracle {PLAIN}\ndef \"Other\" creature 2/2");
    let Err(p) = dsl::parse(&scn(&defs, "power @b 7")) else {
        panic!("mixed defs parsed");
    };
    assert!(p.msg.contains("only oracle defs"), "{p:?}");
}

/// Re-runs this binary on `child` with no release at `GX_ORACLE_DIR` (the
/// producer's gate opens once per process, so the env cannot change in-process).
fn child_with_no_release(require: bool) {
    let mut cmd = std::process::Command::new(std::env::current_exe().expect("test exe"));
    cmd.args(["--exact", "missing_release_child", "--nocapture"])
        .env("GX_ORACLE_DIR", "/nonexistent-oracle-release")
        .env(
            "ORACLE_FACE_CHILD",
            if require { "require" } else { "plain" },
        )
        .env_remove("GX_ORACLE_RUNFILE");
    if require {
        cmd.env("GX_ORACLE_REQUIRE", "1");
    } else {
        cmd.env_remove("GX_ORACLE_REQUIRE");
    }
    let out = cmd.output().expect("spawn");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Without the release the scenario proves nothing (`NotImpl`, naming where
/// the release goes); with `GX_ORACLE_REQUIRE` it fails.
#[test]
fn a_missing_release_is_not_impl_unless_required() {
    child_with_no_release(false);
    child_with_no_release(true);
}

#[test]
fn missing_release_child() {
    let Ok(mode) = std::env::var("ORACLE_FACE_CHILD") else {
        return;
    };
    let defs = format!("def \"Plain Bear\" oracle {PLAIN}");
    let o = outcome(&scn(&defs, "power @b 7"));
    match (mode.as_str(), o) {
        ("plain", Outcome::NotImpl(p)) => {
            assert!(
                p.iter().any(|p| p.msg.contains(".cards/oracle-grammar")),
                "{p:?}"
            );
        }
        ("require", Outcome::Fail(_)) => {}
        (m, o) => panic!("{m}: {o:?}"),
    }
}

/// Face mutants run in the shared face build and are killed by real-card
/// scenarios, including `Hooks::row` mutants that previously read `dsl::Def`
/// (`FaceSizeDropped`, `VehicleSizeZero`) and `cr_2_3::face` mutants
/// (`PowerOffByOne`, `NoCreatureTypes`).
#[test]
fn face_mutants_fire_and_are_killed_on_real_cards() {
    if !have_release() {
        return;
    }
    let defs = format!("def \"Plain Bear\" oracle {PLAIN}");
    let text = scn(&defs, "has-type @b creature\npower @b 7\ntoughness @b 6");
    assert_eq!(outcome(&text), Outcome::Pass);
    for m in [
        Mutation::FaceSizeDropped,
        Mutation::PowerOffByOne,
        Mutation::NoCreatureTypes,
    ] {
        assert!(
            matches!(outcome_with(&text, m), Outcome::Fail(_)),
            "face mutant {m:?} should fail on real card"
        );
    }

    // `VehicleSizeZero` (Hooks::row using FaceCtx::is_vehicle) is killed by a
    // real-card Vehicle scenario that has no DSL defs.
    let root = ledger::root().expect("repo root");
    let path = root
        .join("scenarios")
        .join("702/a-real-vehicle-crewed-is-a-noncreature-next-turn.scn");
    let vpin = Pin::parse("702.122\n");
    let clean = run::run_file(&root, &path, &vpin, &mut CoreEngine::new());
    assert_eq!(clean.outcome, Outcome::Pass);
    let killed = run::run_file(
        &root,
        &path,
        &vpin,
        &mut CoreEngine::mutant(Mutation::VehicleSizeZero),
    );
    assert!(
        matches!(killed.outcome, Outcome::Fail(_)),
        "VehicleSizeZero must fire on real Vehicle face and fail the scenario: {:?}",
        killed.outcome
    );
}
