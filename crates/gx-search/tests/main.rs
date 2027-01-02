//! Every integration test of `gx-search`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-search --test tests <name>::`). A new file gets its line below, in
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
    batched_mcts = "batched_mcts.rs",
    belief_pins = "belief_pins.rs",
    deal_rows = "deal_rows.rs",
    dup_rollouts = "dup_rollouts.rs",
    eval_net = "eval_net.rs",
    fair = "fair.rs",
    foretold_links = "foretold_links.rs",
    held_worlds = "held_worlds.rs",
    in_force = "in_force.rs",
    playout = "playout.rs",
    pvs = "pvs.rs",
    repeat = "repeat.rs",
    secret_answers = "secret_answers.rs",
    sim = "sim.rs",
    tree = "tree.rs",
    tree_opts = "tree_opts.rs",
}
