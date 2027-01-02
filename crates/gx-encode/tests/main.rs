//! Every integration test of `gx-encode`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-encode --test tests <name>::`). A new file gets its line below, in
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
    abilities_now = "abilities_now.rs",
    blocks_of_another_player = "blocks_of_another_player.rs",
    card_facts = "card_facts.rs",
    card_templates = "card_templates.rs",
    choose_name = "choose_name.rs",
    choose_object_operand = "choose_object_operand.rs",
    conformance = "conformance.rs",
    convoke_and_name_decode = "convoke_and_name_decode.rs",
    face_down_view = "face_down_view.rs",
    face_mode = "face_mode.rs",
    fx12_damage_amount = "fx12_damage_amount.rs",
    library_pick = "library_pick.rs",
    more_counters = "more_counters.rs",
    object_keywords = "object_keywords.rs",
    registry = "registry.rs",
    relations = "relations.rs",
    round_picks = "round_picks.rs",
    row_refs = "row_refs.rs",
    rows2 = "rows2.rs",
    rows3 = "rows3.rs",
    rows4 = "rows4.rs",
    schema = "schema.rs",
    seat_view_complete = "seat_view_complete.rs",
    seat_view_extra = "seat_view_extra.rs",
    seat_view_fast = "seat_view_fast.rs",
    seat_view_lazy = "seat_view_lazy.rs",
    seat_view_object_at = "seat_view_object_at.rs",
    template_numbers = "template_numbers.rs",
    view_fixes = "view_fixes.rs",
    viewer_handles = "viewer_handles.rs",
}
