//! Every integration test of `gx-blob`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-blob --test tests <name>::`). A new file gets its line below, in
//! order (`tools/static/test_binaries.py`); Bazel finds the files itself and bundles
//! them (`gx_tests`, tools/build/tests.bzl).

// A helper module (`tests/common/mod.rs`) is each including file's own copy, as it was when every
// file was its own binary, and as it is in Bazel's bundles, which hold only some of the files.
#![allow(clippy::duplicate_mod)]

gx_alloc::install!(root);

/// `name = "name.rs"`: `mod name;` loaded by `#[path]`, as Bazel's bundles load it, so a
/// file's own `#[path]` children resolve the same in both builds.
macro_rules! files {
    ($($name:ident = $path:literal,)*) => { $( #[path = $path] mod $name; )* };
}

files! {
    canon = "canon.rs",
    canon_facts = "canon_facts.rs",
    codec = "codec.rs",
    delayed_number = "delayed_number.rs",
    diff = "diff.rs",
    diff_fields = "diff_fields.rs",
    diff_sections = "diff_sections.rs",
    face_down_numbers = "face_down_numbers.rs",
    fnv_zero_runs = "fnv_zero_runs.rs",
    fx_blob = "fx_blob.rs",
    r#gen = "gen.rs",
    held_face_down = "held_face_down.rs",
    left_rows = "left_rows.rs",
    lone_group = "lone_group.rs",
    older_save = "older_save.rs",
    pending_sparse = "pending_sparse.rs",
    public_incarnation = "public_incarnation.rs",
    redact_hidden = "redact_hidden.rs",
}
