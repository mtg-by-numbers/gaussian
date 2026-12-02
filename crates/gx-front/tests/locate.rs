//! Where the card data is found (gx-front::ogram::locate): `GX_ORACLE_DIR`
//! first and alone, else the workspace's `.cards/oracle-grammar/`; with
//! `GX_ORACLE_REQUIRE` set to anything but empty or `0`, a missing release
//! panics instead of skipping.
//! Needs no card data and sets no process environment.

gx_alloc::install!();

use gx_front::ogram::{ABSENT, env_dir, locate, required};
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

#[test]
fn the_variable_names_the_directory() {
    let d = release("locate-env");
    assert_eq!(locate(Some(&d), true, Path::new(NOWHERE)), Some(d));
}

#[test]
fn the_workspace_path_is_the_fallback() {
    let ws = scratch("locate-ws");
    let d = ws.join(".cards/oracle-grammar");
    std::fs::create_dir_all(&d).expect("dir");
    std::fs::write(d.join("manifest.json"), b"{}").expect("manifest");
    assert_eq!(locate(None, false, &ws), Some(d));
}

#[test]
fn a_set_variable_is_never_masked_by_the_workspace() {
    let ws = scratch("locate-masked");
    let d = ws.join(".cards/oracle-grammar");
    std::fs::create_dir_all(&d).expect("dir");
    std::fs::write(d.join("manifest.json"), b"{}").expect("manifest");
    assert_eq!(locate(Some(Path::new(NOWHERE)), false, &ws), None);
}

#[test]
fn absent_skips_when_not_required() {
    assert_eq!(
        locate(Some(Path::new(NOWHERE)), false, Path::new(NOWHERE)),
        None
    );
    assert_eq!(locate(None, false, Path::new(NOWHERE)), None);
}

#[test]
fn absent_fails_when_required() {
    let r = std::panic::catch_unwind(|| locate(Some(Path::new(NOWHERE)), true, Path::new(NOWHERE)));
    let msg = r.expect_err("a required release that is absent panics");
    let msg = msg.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(msg.contains(ABSENT) && msg.contains(NOWHERE), "{msg}");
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
