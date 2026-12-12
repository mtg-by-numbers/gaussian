//! Every integration test of `gx-web`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-web --test tests <name>::`). A new file gets its line below, in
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
    art = "art.rs",
    choose_object_label = "choose_object_label.rs",
    choose_operand_label = "choose_operand_label.rs",
    choose_topic_label = "choose_topic_label.rs",
    choose_yes_no_label = "choose_yes_no_label.rs",
    convoke_pay_label = "convoke_pay_label.rs",
    face_down_board = "face_down_board.rs",
    stack_combat_facts = "stack_combat_facts.rs",
    web_book = "web_book.rs",
    web_bounds = "web_bounds.rs",
    web_census = "web_census.rs",
    web_cmdr = "web_cmdr.rs",
    web_cmdr_ids = "web_cmdr_ids.rs",
    web_doors = "web_doors.rs",
    web_frames = "web_frames.rs",
    web_game = "web_game.rs",
    web_legal = "web_legal.rs",
    web_lobby = "web_lobby.rs",
    web_native_seat = "web_native_seat.rs",
    web_past_view = "web_past_view.rs",
    web_reference = "web_reference.rs",
    web_start = "web_start.rs",
    web_watch = "web_watch.rs",
}
