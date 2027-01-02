//! Every integration test of `gx-prog`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-prog --test tests <name>::`). A new file gets its line below, in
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
    atom_rows = "atom_rows.rs",
    attached_to_atom = "attached_to_atom.rs",
    chosen_kinds = "chosen_kinds.rs",
    counter_atom = "counter_atom.rs",
    declared_atom = "declared_atom.rs",
    delayed_source = "delayed_source.rs",
    entry_size = "entry_size.rs",
    family_atom = "family_atom.rs",
    filter_anyclause = "filter_anyclause.rs",
    filter_operand = "filter_operand.rs",
    filter_record = "filter_record.rs",
    filter_zone = "filter_zone.rs",
    format_deck = "format_deck.rs",
    format_deck_commander = "format_deck_commander.rs",
    format_rules = "format_rules.rs",
    r#gen = "gen.rs",
    headroom = "headroom.rs",
    history_atom = "history_atom.rs",
    host_atom = "host_atom.rs",
    host_ref_atom = "host_ref_atom.rs",
    id_registry = "id_registry.rs",
    meld_partner_atom = "meld_partner_atom.rs",
    op_alloc = "op_alloc.rs",
    op_catalogue = "op_catalogue.rs",
    op_golden = "op_golden.rs",
    op_roundtrip = "op_roundtrip.rs",
    parity_atom = "parity_atom.rs",
    printed_atom = "printed_atom.rs",
    sat_i16 = "sat_i16.rs",
    shares_name_atom = "shares_name_atom.rs",
    shares_sig_atom = "shares_sig_atom.rs",
    smoke = "smoke.rs",
    table_names = "table_names.rs",
    touch = "touch.rs",
    turn_history_atom = "turn_history_atom.rs",
    worn_atom = "worn_atom.rs",
    x_mask = "x_mask.rs",
}
