//! Every integration test of `gx-run`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-run --test tests <name>::`). A new file gets its line below, in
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
    botkit = "botkit.rs",
    census_replay = "census_replay.rs",
    faults = "faults.rs",
    game_record = "game_record.rs",
    game_seed = "game_seed.rs",
    inspect = "inspect.rs",
    live_http = "live_http.rs",
    live_query = "live_query.rs",
    mistakes = "mistakes.rs",
    outside_bot = "outside_bot.rs",
    pair_batch = "pair_batch.rs",
    pauper_pair = "pauper_pair.rs",
    regret_walk = "regret_walk.rs",
    seat_balance = "seat_balance.rs",
    seat_fair = "seat_fair.rs",
    train_record = "train_record.rs",
    two_seat_net = "two_seat_net.rs",
    watched_games = "watched_games.rs",
}
