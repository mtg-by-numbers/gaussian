//! A release that is not the pin (`ogram::Release::open_unpinned`): checked
//! against its own `SHA256SUMS`, never against the pins. The refusal cases build
//! a tiny release in a scratch directory and need no card data; the one that
//! opens the pinned release both ways needs it and skips (saying so) without.

gx_alloc::install!();

use gx_front::ogram::{self, Error, Release};
use gx_front::{lower, sha256};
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

/// A release directory of invented bytes whose sums are consistent: the
/// archives are never inflated here, only hashed, so any bytes do. `version` is
/// the schema version the manifest and the schema file state.
fn release(name: &str, version: i64) -> PathBuf {
    let d = scratch(name);
    let (faces, source) = (b"invented faces".as_slice(), b"invented source".as_slice());
    let manifest = format!(
        r#"{{"tag":"faces-invented-1","model":{{"schema_version":{version}}},"assets":{{"faces.jsonl.gz":{{"sha256":"{}"}}}},"source_oracle":{{"sha256":"{}"}}}}"#,
        sha256::hex(faces),
        sha256::hex(source)
    );
    let schema = format!(r#"{{"schema_version":{version}}}"#);
    let sums = format!(
        "{}  faces.jsonl.gz\n{}  manifest.json\n{}  oracle-source.jsonl.gz\n",
        sha256::hex(faces),
        sha256::hex(manifest.as_bytes()),
        sha256::hex(source)
    );
    for (file, body) in [
        ("faces.jsonl.gz", faces),
        ("oracle-source.jsonl.gz", source),
        ("manifest.json", manifest.as_bytes()),
        (ogram::SCHEMA_FILE, schema.as_bytes()),
        ("SHA256SUMS", sums.as_bytes()),
    ] {
        std::fs::write(d.join(file), body).expect("write the release file");
    }
    d
}

fn refused(dir: &Path) -> Error {
    match Release::open_unpinned(dir) {
        Ok(_) => panic!("{} was opened", dir.display()),
        Err(e) => e,
    }
}

#[test]
fn a_release_that_is_not_the_pin_opens_by_its_own_sums() {
    let d = release("unpinned-ok", ogram::SCHEMA_VERSION);
    let rel = Release::open_unpinned(&d).expect("consistent sums open");
    assert_eq!(rel.tag(), "faces-invented-1");
    assert!(rel.is_unpinned());
    // The pinned open still refuses it: its hashes are not the pins.
    assert!(matches!(Release::open(&d), Err(Error::Pin(_))));
}

#[test]
fn faces_that_hash_differently_from_the_sums_are_refused() {
    let d = release("unpinned-faces", ogram::SCHEMA_VERSION);
    std::fs::write(d.join("faces.jsonl.gz"), b"another face").expect("alter the faces");
    assert!(matches!(refused(&d), Error::Hash("faces.jsonl.gz")));
}

#[test]
fn a_manifest_that_hashes_differently_from_the_sums_is_refused() {
    let d = release("unpinned-manifest", ogram::SCHEMA_VERSION);
    let m = std::fs::read_to_string(d.join("manifest.json")).expect("manifest");
    std::fs::write(d.join("manifest.json"), m.replace("invented-1", "invented-2"))
        .expect("alter the manifest");
    assert!(matches!(refused(&d), Error::Hash("manifest.json")));
}

#[test]
fn another_schema_version_is_refused() {
    let d = release("unpinned-schema", ogram::SCHEMA_VERSION + 1);
    assert!(matches!(refused(&d), Error::Pin("manifest schema_version")));
}

#[test]
fn a_schema_file_of_another_version_is_refused() {
    let d = release("unpinned-schema-file", ogram::SCHEMA_VERSION);
    std::fs::write(
        d.join(ogram::SCHEMA_FILE),
        format!(r#"{{"schema_version":{}}}"#, ogram::SCHEMA_VERSION + 1),
    )
    .expect("alter the schema file");
    assert!(matches!(refused(&d), Error::Pin("schema schema_version")));
}

#[test]
fn the_pinned_release_gives_one_verdict_table_opened_either_way() {
    let Some(dir) = ogram::default_dir() else {
        println!("unpinned: SKIP: {}", ogram::ABSENT);
        return;
    };
    let pinned = Release::open(&dir).expect("the pinned release checks");
    let unpinned = Release::open_unpinned(&dir).expect("its own sums check");
    assert_eq!(unpinned.tag(), ogram::TAG);
    assert_eq!(pinned.pool().expect("pool"), unpinned.pool().expect("pool"));
    let (a, b) = (scratch("unpinned-a"), scratch("unpinned-b"));
    lower::census_into(&pinned, &a).expect("the pinned census");
    lower::census_into(&unpinned, &b).expect("the unpinned census");
    for name in ["verdicts.tsv", "lowered.jsonl", "lowered.idx"] {
        let (x, y) = (std::fs::read(a.join(name)), std::fs::read(b.join(name)));
        assert_eq!(x.expect("pinned file"), y.expect("unpinned file"), "{name}");
    }
    // The key says so: it is never the shared census's.
    let key = std::fs::read_to_string(b.join("key.txt")).expect("key.txt");
    assert!(key.starts_with(&format!("UNPINNED {} ", ogram::TAG)), "{key}");
    assert_ne!(key, std::fs::read_to_string(a.join("key.txt")).expect("key.txt"));
}

#[test]
fn a_named_pool_replaces_the_legality_rule() {
    let Some(dir) = ogram::default_dir() else {
        println!("unpinned: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open_unpinned(&dir).expect("its own sums check");
    let pool = rel.pool().expect("pool");
    let one: std::collections::BTreeSet<String> = pool.iter().take(3).cloned().collect();
    let rel = rel.with_pool_ids(one.clone());
    assert_eq!(rel.pool().expect("named pool"), one);
    let mut seen = std::collections::BTreeSet::new();
    rel.faces(|f, _| {
        if f.pool {
            seen.insert(f.oracle_id.clone());
        }
    })
    .expect("faces");
    assert_eq!(seen, one);
}

/// [`release`] with its manifest rewritten by `edit` and the manifest's sums
/// line made to match, so only what the manifest names disagrees.
fn release_with_manifest(name: &str, edit: impl Fn(&str) -> String) -> PathBuf {
    let d = release(name, ogram::SCHEMA_VERSION);
    let old = std::fs::read_to_string(d.join("manifest.json")).expect("manifest");
    let new = edit(&old);
    assert_ne!(old, new, "the edit changes the manifest");
    std::fs::write(d.join("manifest.json"), &new).expect("rewrite the manifest");
    let sums = std::fs::read_to_string(d.join("SHA256SUMS")).expect("sums");
    let sums = sums.replace(&sha256::hex(old.as_bytes()), &sha256::hex(new.as_bytes()));
    std::fs::write(d.join("SHA256SUMS"), sums).expect("rewrite the sums");
    d
}

#[test]
fn a_manifest_naming_other_faces_than_the_sums_is_refused() {
    let faces = sha256::hex(b"invented faces");
    let d = release_with_manifest("unpinned-named-faces", |m| {
        m.replace(&faces, &sha256::hex(b"other faces"))
    });
    assert!(matches!(refused(&d), Error::Pin("manifest faces sha256")));
}

#[test]
fn a_manifest_naming_another_source_than_the_sums_is_refused() {
    let source = sha256::hex(b"invented source");
    let d = release_with_manifest("unpinned-named-source", |m| {
        m.replace(&source, &sha256::hex(b"other source"))
    });
    assert!(matches!(refused(&d), Error::Pin("manifest source sha256")));
}

#[test]
fn a_source_archive_that_hashes_differently_from_the_sums_is_refused() {
    let d = release("unpinned-source", ogram::SCHEMA_VERSION);
    std::fs::write(d.join("oracle-source.jsonl.gz"), b"another source").expect("alter it");
    assert!(matches!(refused(&d), Error::Hash("oracle-source.jsonl.gz")));
}

/// The pinned release's files linked into a fresh scratch directory, so its
/// caches beside the release are this test's own.
fn linked_release(name: &str, from: &Path) -> PathBuf {
    let d = scratch(name);
    for f in [
        "faces.jsonl.gz",
        "oracle-source.jsonl.gz",
        "manifest.json",
        "SHA256SUMS",
        ogram::SCHEMA_FILE,
    ] {
        std::os::unix::fs::symlink(from.join(f), d.join(f)).expect("link a release file");
    }
    d
}

/// #6199: a named pool's tables are held per selection, and the caches beside
/// the release (the rule's pool only) are neither read nor written for it.
#[test]
fn a_named_pool_neither_reads_nor_leaves_the_rule_pools_tables() {
    let Some(dir) = ogram::default_dir() else {
        println!("unpinned: SKIP: {}", ogram::ABSENT);
        return;
    };
    let d = linked_release("unpinned-named-memo", &dir);
    // Seed the rule's-pool caches with a table no named pool can be: a named
    // run that read them would return it.
    let key = lower::cache::key();
    let seeded = lower::cache::seal(b"seeded-only\n");
    let (vpath, lpath) = (
        d.join(format!("verdicts-{key}.tsv")),
        d.join(format!("lowered-{key}.jsonl")),
    );
    std::fs::write(&vpath, &seeded).expect("seed the verdicts cache");
    std::fs::write(&lpath, lower::cache::seal(b"")).expect("seed the lowered cache");
    let open = || Release::open(&d).expect("the pinned release checks");
    let pool: Vec<String> = open().pool().expect("pool").into_iter().collect();
    let (a, b): (std::collections::BTreeSet<String>, std::collections::BTreeSet<String>) = (
        pool.iter().take(20).cloned().collect(),
        pool.iter().skip(20).take(20).cloned().collect(),
    );
    for ids in [&a, &b, &a] {
        let named = open().with_pool_ids(ids.clone());
        let verdicts = lower::verdicts_shared(&named).expect("named verdicts");
        assert!(verdicts.keys().eq(ids.iter()), "a named pool's verdicts are its own");
        let lowered: Vec<_> = verdicts.iter().filter(|(_, ks)| ks.is_empty()).map(|(id, _)| id).collect();
        let cards = lower::cached_shared(&named).expect("named cards");
        assert!(cards.iter().map(|c| &c.oracle_id).eq(lowered), "a named pool's cards are its own");
        lower::census(&named).expect("named census");
    }
    // The rule's pool still reads its own table (the seed, or the shared
    // census under Bazel), never a named pool's.
    let full = lower::verdicts_shared(&open()).expect("the rule's verdicts");
    assert!(!full.keys().eq(a.iter()) && !full.keys().eq(b.iter()), "a named table leaked");
    assert_eq!(std::fs::read(&vpath).expect("seed"), seeded, "the seed was overwritten");
    let left: Vec<String> = std::fs::read_dir(&d)
        .expect("scratch")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("lowered-") || n.starts_with("verdicts-"))
        .collect();
    assert_eq!(left.len(), 2, "a named pool wrote a cache beside the release: {left:?}");
}
