//! Every integration test of `gx-train`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-train --test tests <name>::`). A new file gets its line below, in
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
    attn = "attn.rs",
    attn_grad = "attn_grad.rs",
    cards = "cards.rs",
    checks = "checks.rs",
    corpus = "corpus.rs",
    layer = "layer.rs",
    mlp3_export = "mlp3_export.rs",
    mlp3_fit = "mlp3_fit.rs",
    mlp3_fwd = "mlp3_fwd.rs",
    mlp3_grad = "mlp3_grad.rs",
    mlp3_input = "mlp3_input.rs",
    net = "net.rs",
    param = "param.rs",
    quant = "quant.rs",
    score = "score.rs",
    td_target = "td_target.rs",
    train = "train.rs",
    two_seat = "two_seat.rs",
}
