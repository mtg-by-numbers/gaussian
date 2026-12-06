//! Where the card data is found (`gx-front::ogram::locate`) and where derived
//! caches go (`gx-front::ogram::cache_dir_with`): `GX_ORACLE_DIR` first and
//! alone, else `GX_ORACLE_RUNFILE` resolved under `TEST_SRCDIR` (or
//! `RUNFILES_DIR`), else the workspace's `.cards/oracle-grammar/`; with
//! `GX_ORACLE_REQUIRE` set to anything but empty or `0`, a missing release
//! panics instead of skipping.
//! Needs no card data and sets no process environment.

gx_alloc::install!();

use gx_front::ogram::{ABSENT, Env, RUNFILE_ENV, cache_dir_with, env_dir, locate, required};
use std::path::{Path, PathBuf};

/// A scratch directory: Bazel's `TEST_TMPDIR`, else Cargo's per-target one.
fn scratch(name: &str) -> PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(PathBuf::from))
        .expect("TEST_TMPDIR (Bazel) or CARGO_TARGET_TMPDIR (Cargo)");
    let d = base.join(name);
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

fn release(name: &str) -> PathBuf {
    let d = scratch(name);
    std::fs::write(d.join("manifest.json"), b"{}").expect("manifest");
    d
}

const NOWHERE: &str = "/nonexistent/gx-oracle-dir";

fn env_basic<'a>(dir: Option<&'a Path>, require: bool, workspace: &'a Path) -> Env<'a> {
    Env {
        dir,
        runfile: None,
        runfiles_dir: None,
        require,
        workspace,
    }
}

fn absent_message(f: impl FnOnce() -> Option<PathBuf> + std::panic::UnwindSafe) -> String {
    let r = std::panic::catch_unwind(f);
    let msg = r.expect_err("a required release that is absent panics");
    msg.downcast_ref::<String>().cloned().unwrap_or_default()
}

#[test]
fn the_variable_names_the_directory() {
    let d = release("locate-env");
    assert_eq!(
        locate(env_basic(Some(&d), true, Path::new(NOWHERE))),
        Some(d)
    );
}

#[test]
fn the_workspace_path_is_the_fallback() {
    let ws = scratch("locate-ws");
    let d = ws.join(".cards/oracle-grammar");
    std::fs::create_dir_all(&d).expect("dir");
    std::fs::write(d.join("manifest.json"), b"{}").expect("manifest");
    assert_eq!(locate(env_basic(None, false, &ws)), Some(d));
}

#[test]
fn a_set_variable_is_never_masked_by_the_workspace() {
    let ws = scratch("locate-masked");
    let d = ws.join(".cards/oracle-grammar");
    std::fs::create_dir_all(&d).expect("dir");
    std::fs::write(d.join("manifest.json"), b"{}").expect("manifest");
    assert_eq!(
        locate(env_basic(Some(Path::new(NOWHERE)), false, &ws)),
        None
    );
}

#[test]
fn absent_skips_when_not_required() {
    assert_eq!(
        locate(env_basic(
            Some(Path::new(NOWHERE)),
            false,
            Path::new(NOWHERE)
        )),
        None
    );
    assert_eq!(locate(env_basic(None, false, Path::new(NOWHERE))), None);
}

#[test]
fn absent_fails_when_required() {
    let msg = absent_message(|| {
        locate(env_basic(
            Some(Path::new(NOWHERE)),
            true,
            Path::new(NOWHERE),
        ))
    });
    assert!(msg.contains(ABSENT) && msg.contains(NOWHERE), "{msg}");
}

#[test]
fn required_with_no_variable_and_no_workspace_release_fails() {
    let msg = absent_message(|| locate(env_basic(None, true, Path::new(NOWHERE))));
    assert!(msg.contains(ABSENT), "{msg}");
}

#[test]
fn required_with_a_missing_variable_dir_never_falls_back() {
    let ws = scratch("locate-required-masked");
    let d = ws.join(".cards/oracle-grammar");
    std::fs::create_dir_all(&d).expect("dir");
    std::fs::write(d.join("manifest.json"), b"{}").expect("manifest");
    let msg = absent_message(|| locate(env_basic(Some(Path::new(NOWHERE)), true, &ws)));
    assert!(msg.contains(ABSENT) && msg.contains(NOWHERE), "{msg}");
}

#[test]
fn required_with_a_workspace_release_succeeds() {
    let ws = scratch("locate-required-ws");
    let d = ws.join(".cards/oracle-grammar");
    std::fs::create_dir_all(&d).expect("dir");
    std::fs::write(d.join("manifest.json"), b"{}").expect("manifest");
    assert_eq!(locate(env_basic(None, true, &ws)), Some(d));
}

#[test]
fn runfile_resolves_under_test_srcdir() {
    let root = scratch("locate-runfiles");
    let rel = root.join("+oracle+oracle_grammar");
    std::fs::create_dir_all(&rel).expect("runfile repo dir");
    std::fs::write(rel.join("manifest.json"), b"{}").expect("manifest");
    let rf = Path::new("+oracle+oracle_grammar/manifest.json");
    assert_eq!(
        locate(Env {
            dir: None,
            runfile: Some(rf),
            runfiles_dir: Some(&root),
            require: true,
            workspace: Path::new(NOWHERE),
        }),
        Some(rel)
    );
}

#[test]
fn runfile_without_test_srcdir_is_ignored_or_panics_when_required() {
    let ws = scratch("locate-runfile-no-root");
    let d = ws.join(".cards/oracle-grammar");
    std::fs::create_dir_all(&d).expect("dir");
    std::fs::write(d.join("manifest.json"), b"{}").expect("manifest");
    let rf = Path::new("+oracle+oracle_grammar/manifest.json");

    assert_eq!(
        locate(Env {
            dir: None,
            runfile: Some(rf),
            runfiles_dir: None,
            require: false,
            workspace: &ws,
        }),
        None
    );

    let msg = absent_message(|| {
        locate(Env {
            dir: None,
            runfile: Some(rf),
            runfiles_dir: None,
            require: true,
            workspace: &ws,
        })
    });
    assert!(
        msg.contains(ABSENT) && msg.contains(RUNFILE_ENV) && msg.contains("TEST_SRCDIR"),
        "{msg}"
    );
}

#[test]
fn dir_env_wins_over_runfile_and_workspace() {
    let explicit = release("locate-dir-wins");
    let root = scratch("locate-dir-wins-runfiles");
    let rf_dir = root.join("+oracle+oracle_grammar");
    std::fs::create_dir_all(&rf_dir).expect("runfile repo dir");
    std::fs::write(rf_dir.join("manifest.json"), b"{}").expect("manifest");
    let rf = Path::new("+oracle+oracle_grammar/manifest.json");

    assert_eq!(
        locate(Env {
            dir: Some(&explicit),
            runfile: Some(rf),
            runfiles_dir: Some(&root),
            require: true,
            workspace: Path::new(NOWHERE),
        }),
        Some(explicit)
    );

    // A missing GX_ORACLE_DIR is never masked by a present runfile either.
    assert_eq!(
        locate(Env {
            dir: Some(Path::new(NOWHERE)),
            runfile: Some(rf),
            runfiles_dir: Some(&root),
            require: false,
            workspace: Path::new(NOWHERE),
        }),
        None
    );
}

#[test]
fn a_linked_release_that_cannot_be_read_fails_naming_the_path() {
    // GX_ORACLE_DIR set to a place with no manifest: loud, even unrequired.
    let empty = scratch("locate-linked-empty");
    let msg = absent_message(|| locate(env_basic(Some(&empty), false, Path::new(NOWHERE))));
    assert!(msg.contains(&empty.display().to_string()), "{msg}");

    // A workspace link that exists but holds no manifest: loud.
    let ws = scratch("locate-linked-ws");
    let d = ws.join(".cards/oracle-grammar");
    std::fs::create_dir_all(&d).expect("dir");
    let msg = absent_message(|| locate(env_basic(None, false, &ws)));
    assert!(msg.contains(&d.display().to_string()), "{msg}");

    // A dangling symlink counts as linked.
    #[cfg(unix)]
    {
        let ws = scratch("locate-linked-dangling");
        let cards = ws.join(".cards");
        std::fs::create_dir_all(&cards).expect("dir");
        let link = cards.join("oracle-grammar");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(ws.join("gone"), &link).expect("symlink");
        let msg = absent_message(|| locate(env_basic(None, false, &ws)));
        assert!(msg.contains(&link.display().to_string()), "{msg}");
    }

    // GX_ORACLE_DIR naming nothing at all is the explicit opt-out.
    assert_eq!(
        locate(env_basic(Some(Path::new(NOWHERE)), false, &ws)),
        None
    );

    // No variable and no link: today's skip.
    assert_eq!(locate(env_basic(None, false, Path::new(NOWHERE))), None);
}

#[test]
fn derived_caches_route_to_test_tmpdir_only_for_runfiles_release() {
    let root = Path::new("/runfiles");
    let rf = Path::new("+oracle+oracle_grammar/manifest.json");
    let rf_dir = Path::new("/runfiles/+oracle+oracle_grammar");
    let tmp = Path::new("/bazel-tmp");
    let other = Path::new("/other/release");

    // Runfile source + TEST_TMPDIR -> TEST_TMPDIR.
    assert_eq!(
        cache_dir_with(rf_dir, None, Some(rf), Some(root), Some(tmp)),
        tmp
    );
    // GX_ORACLE_DIR wins -> keep beside the release.
    assert_eq!(
        cache_dir_with(rf_dir, Some(rf_dir), Some(rf), Some(root), Some(tmp)),
        rf_dir
    );
    // Explicit non-runfile release dir -> keep beside that release.
    assert_eq!(
        cache_dir_with(other, None, Some(rf), Some(root), Some(tmp)),
        other
    );
    // No TEST_TMPDIR -> keep beside the release.
    assert_eq!(
        cache_dir_with(rf_dir, None, Some(rf), Some(root), None),
        rf_dir
    );
}

#[test]
fn any_value_but_empty_or_zero_requires() {
    assert!(!required(None));
    assert!(!required(Some("".as_ref())));
    assert!(!required(Some("0".as_ref())));
    for v in ["1", "true", "yes", "TRUE", "2"] {
        assert!(required(Some(v.as_ref())), "{v} must require the release");
    }
}

#[test]
fn an_empty_directory_variable_is_unset() {
    assert_eq!(env_dir(None), None);
    assert_eq!(env_dir(Some("".into())), None);
    assert_eq!(env_dir(Some("/x".into())), Some(PathBuf::from("/x")));
}
