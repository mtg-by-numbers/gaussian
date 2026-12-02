//! Tests for `scenarios/variant-only.txt` (`D-LG1`): variant-only CR subrules
//! read `n/a`, problems name `scenarios/variant-only.txt:N`, and the committed
//! repo list parses cleanly.

use super::result;
use gx_scenario::ledger::{self, Status};
use gx_scenario::run::Outcome;
use std::path::{Path, PathBuf};

/// A clean scratch directory: Bazel's `TEST_TMPDIR`, else Cargo's per-target one.
fn scratch(name: &str) -> PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(PathBuf::from))
        .expect("TEST_TMPDIR (Bazel) or CARGO_TARGET_TMPDIR (Cargo)");
    let d = base.join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent");
    }
    std::fs::write(path, text).expect("write fixture file");
}

fn write_minimal_repo(root: &Path) {
    write(
        &root.join("tools/spike/cr-ids.txt"),
        "# ids\n200\n200.1\n200.1a\n200.1b\n",
    );
    write(
        &root.join("docs/rules/x.md"),
        "\
| CR | Subject | Home | Mechanism |
|---|---|---|---|
| 200 | Group title | none | `definition` |
| 200.1 | Title rule | `gx-core::exec` | `op` |
| 200.1a | Base subrule | `gx-core::exec` | `op` |
| 200.1b | Variant subrule | `gx-core::exec` | `op` |
",
    );
}

#[test]
fn variant_only_ids_read_na() {
    let root = scratch("ledger-variant-only-na");
    write_minimal_repo(&root);
    let pass = [result(
        "scenarios/200/a.scn",
        &["200.1", "200.1a"],
        2,
        Outcome::Pass,
    )];
    let status_of = |inputs: &ledger::Inputs, id: &str| {
        ledger::derive_with(
            &inputs.pin,
            &inputs.homes,
            &inputs.multi,
            &inputs.unobservable,
            &pass,
        )
        .into_iter()
        .find(|r| r.id == id)
        .map(|r| r.status)
    };

    // Without scenarios/variant-only.txt, 200.1b is not-impl and holds 200.1 at partial.
    let without = ledger::inputs(&root).expect("inputs without variant-only");
    assert!(without.problems.is_empty(), "{:?}", without.problems);
    assert_eq!(status_of(&without, "200.1b"), Some(Status::NotImpl));
    assert_eq!(status_of(&without, "200.1"), Some(Status::Partial));

    // With scenarios/variant-only.txt listing 200.1b, 200.1b reads n/a and 200.1 follows.
    write(
        &root.join("scenarios/variant-only.txt"),
        "# variant-only\n200.1b casual variant gaussian does not play\n",
    );
    let with = ledger::inputs(&root).expect("inputs with variant-only");
    assert!(with.problems.is_empty(), "{:?}", with.problems);
    assert_eq!(status_of(&with, "200.1b"), Some(Status::NA));
    assert_eq!(status_of(&with, "200.1"), Some(Status::Follows));
}

#[test]
fn variant_only_problems_are_reported() {
    let root = scratch("ledger-variant-only-problems");
    write_minimal_repo(&root);
    write(
        &root.join("scenarios/unobservable.txt"),
        "200.1a already listed as unobservable\n",
    );
    write(
        &root.join("scenarios/variant-only.txt"),
        "# comment\n\
         200.1a duplicate across both files\n\
         999.9 not at the pin\n\
         200.1b\n",
    );
    let inputs = ledger::inputs(&root).expect("inputs");
    assert_eq!(inputs.problems.len(), 3, "{:?}", inputs.problems);
    assert!(
        inputs
            .problems
            .iter()
            .any(|p| p.contains("variant-only.txt:2")
                && p.contains("200.1a is in unobservable.txt and variant-only.txt")),
        "{:?}",
        inputs.problems
    );
    assert!(
        inputs
            .problems
            .iter()
            .any(|p| p.contains("variant-only.txt:3") && p.contains("999.9")),
        "{:?}",
        inputs.problems
    );
    assert!(
        inputs
            .problems
            .iter()
            .any(|p| p.contains("variant-only.txt:4") && p.contains("200.1b")),
        "{:?}",
        inputs.problems
    );
}

#[test]
fn real_variant_only_list_is_clean_and_reads_na() {
    let root = ledger::root().expect("repo root");
    let text = std::fs::read_to_string(root.join("scenarios/variant-only.txt"))
        .expect("read scenarios/variant-only.txt");
    let ids: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split_whitespace().next().unwrap_or(""))
        .collect();
    assert!(!ids.is_empty(), "scenarios/variant-only.txt has no ids");

    let inputs = ledger::inputs(&root).expect("ledger inputs");
    assert!(inputs.problems.is_empty(), "{:?}", inputs.problems);
    for id in &ids {
        assert!(inputs.pin.has(id), "{id} not at the pin");
        assert!(
            inputs.unobservable.reason(id).is_some(),
            "{id} missing from inputs.unobservable"
        );
    }
    let rows = ledger::derive_with(
        &inputs.pin,
        &inputs.homes,
        &inputs.multi,
        &inputs.unobservable,
        &[],
    );
    for id in &ids {
        let status = rows.iter().find(|r| r.id == *id).map(|r| r.status);
        assert_eq!(status, Some(Status::NA), "{id} did not read n/a");
    }
}
