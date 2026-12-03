//! Every `.rs` file under `gx-compile/src/` (except `lib.rs`) is listed in
//! [`gx_compile::COMPILE_SOURCES`] so derived caches that depend on
//! `gx-compile` invalidate on any compiler edit. Needs no card data.

gx_alloc::install!();

use gx_compile::COMPILE_SOURCES;
use std::collections::BTreeSet;
use std::path::Path;

const NOT_COMPILE_INPUTS: [&str; 1] = ["lib.rs"];

fn collect_rs(root: &Path, dir: &Path, out: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).expect("read src dir") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            collect_rs(root, &path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let rel = path
                .strip_prefix(root)
                .expect("relative path")
                .to_str()
                .expect("utf-8 path")
                .replace('\\', "/");
            if NOT_COMPILE_INPUTS.contains(&rel.as_str()) {
                continue;
            }
            out.insert(rel);
        }
    }
}

#[test]
fn every_compile_source_is_in_compile_sources() {
    let cargo_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let bazel_dir = Path::new("crates/gx-compile/src");
    let src_dir = if cargo_dir.join("layout.rs").is_file() {
        cargo_dir
    } else if bazel_dir.join("layout.rs").is_file() {
        bazel_dir.to_path_buf()
    } else {
        panic!("src/layout.rs not found under {cargo_dir:?} or {bazel_dir:?}");
    };

    let mut on_disk = BTreeSet::new();
    collect_rs(&src_dir, &src_dir, &mut on_disk);
    assert!(
        on_disk.contains("layout.rs") && on_disk.contains("family.rs"),
        "expected compiler source files in {src_dir:?}"
    );

    let mut listed = BTreeSet::new();
    for &(name, text) in COMPILE_SOURCES {
        assert!(!text.is_empty(), "empty source for {name}");
        assert!(
            listed.insert(name.to_owned()),
            "duplicate entry {name} in COMPILE_SOURCES"
        );
    }
    let missing: Vec<&String> = on_disk.difference(&listed).collect();
    let extra: Vec<&String> = listed.difference(&on_disk).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "COMPILE_SOURCES drifted from src/: missing {missing:?}, not on disk {extra:?}"
    );
}
