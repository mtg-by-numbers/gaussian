//! Every integration test of `gx-policy`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-policy --test tests <name>::`). A new file gets its line below, in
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
    coverage = "coverage.rs",
    draw = "draw.rs",
    fixed = "fixed.rs",
    fixed_choose_object = "fixed_choose_object.rs",
    game = "game.rs",
    hbot = "hbot.rs",
    hbot_ability = "hbot_ability.rs",
    hbot_attack = "hbot_attack.rs",
    hbot_block = "hbot_block.rs",
    hbot_cast = "hbot_cast.rs",
    hbot_choose = "hbot_choose.rs",
    hbot_price = "hbot_price.rs",
    hbot_strength = "hbot_strength.rs",
    heuristic = "heuristic.rs",
    name_choice = "name_choice.rs",
    obs = "obs.rs",
    play_mode = "play_mode.rs",
    policies = "policies.rs",
    random = "random.rs",
    random_uniform = "random_uniform.rs",
    seed = "seed.rs",
    turn_repeat = "turn_repeat.rs",
    with_facts = "with_facts.rs",
    x_target_no_abandon_loop = "x_target_no_abandon_loop.rs",
}
