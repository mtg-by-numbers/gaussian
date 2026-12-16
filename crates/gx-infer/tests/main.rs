//! Every integration test of `gx-infer`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-infer --test tests <name>::`). A new file gets its line below, in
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
    attn_net = "attn_net.rs",
    batch_uds = "batch_uds.rs",
    file = "file.rs",
    kit = "kit.rs",
    mlp2_net = "mlp2_net.rs",
    mlp3_net = "mlp3_net.rs",
    mlp_board = "mlp_board.rs",
    mlp_front = "mlp_front.rs",
    mlp_game = "mlp_game.rs",
    mlp_net = "mlp_net.rs",
    model = "model.rs",
    net_header = "net_header.rs",
    tool = "tool.rs",
}
