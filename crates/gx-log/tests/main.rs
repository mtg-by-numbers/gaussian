//! Every integration test of `gx-log`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-log --test tests <name>::`). A new file gets its line below, in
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
    chain_hash = "chain_hash.rs",
    emit_full = "emit_full.rs",
    full_ring = "full_ring.rs",
    fx12_record = "fx12_record.rs",
    fx_record = "fx_record.rs",
    game_inspect = "game_inspect.rs",
    game_record = "game_record.rs",
    mark_rows = "mark_rows.rs",
    record_checkpoint = "record_checkpoint.rs",
    replay = "replay.rs",
    replay_lost = "replay_lost.rs",
    replay_payloads = "replay_payloads.rs",
    search_record = "search_record.rs",
    staged_framing = "staged_framing.rs",
    trace = "trace.rs",
    train_record = "train_record.rs",
}
