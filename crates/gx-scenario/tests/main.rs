//! Every integration test of `gx-scenario`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-scenario --test tests <name>::`). A new file gets its line below, in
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
    activate_index = "activate_index.rs",
    adventures_mutants = "adventures_mutants.rs",
    aftermath_mutants = "aftermath_mutants.rs",
    alike_check = "alike_check.rs",
    attached_lki_cut = "attached_lki_cut.rs",
    attached_lki_gone = "attached_lki_gone.rs",
    attacking_walker_mutants = "attacking_walker_mutants.rs",
    becomes_mutant = "becomes_mutant.rs",
    blob_link_tag = "blob_link_tag.rs",
    card_abilities = "card_abilities.rs",
    card_table = "card_table.rs",
    choosable_names = "choosable_names.rs",
    cite_homes = "cite_homes.rs",
    colour_only_mutants = "colour_only_mutants.rs",
    coloured_mana_mutants = "coloured_mana_mutants.rs",
    core_copy_mutants = "core_copy_mutants.rs",
    core_link_mutants = "core_link_mutants.rs",
    core_word_mutants = "core_word_mutants.rs",
    corpus = "corpus.rs",
    cost_mod_chosen_mutant = "cost_mod_chosen_mutant.rs",
    dsl = "dsl.rs",
    emblem_mutants = "emblem_mutants.rs",
    engine_core = "engine_core.rs",
    engine_review = "engine_review.rs",
    engine_review_main = "engine_review_main.rs",
    entry_copy_chain = "entry_copy_chain.rs",
    follows_edges_a = "follows_edges_a.rs",
    follows_edges_b = "follows_edges_b.rs",
    fuse_mutants = "fuse_mutants.rs",
    fx8_language = "fx8_language.rs",
    grant_canon = "grant_canon.rs",
    groups = "groups.rs",
    groups_order = "groups_order.rs",
    indicator_mutant = "indicator_mutant.rs",
    known = "known.rs",
    known_shuffle = "known_shuffle.rs",
    ledger = "ledger.rs",
    m1_t8_mutants = "m1_t8_mutants.rs",
    m1_z11_mutants = "m1_z11_mutants.rs",
    m1_z8_mutants = "m1_z8_mutants.rs",
    modes_mutants = "modes_mutants.rs",
    mutant_moves_dirty = "mutant_moves_dirty.rs",
    no_quoted_text = "no_quoted_text.rs",
    optional_discard_pick = "optional_discard_pick.rs",
    oracle_face = "oracle_face.rs",
    owed_moves_dirty = "owed_moves_dirty.rs",
    proliferate_mutants = "proliferate_mutants.rs",
    protection_arg_id = "protection_arg_id.rs",
    real = "real.rs",
    resolve_review = "resolve_review.rs",
    revfix_b1_mutants = "revfix_b1_mutants.rs",
    rules_701_homes = "rules_701_homes.rs",
    run_stops = "run_stops.rs",
    sagas_mutants = "sagas_mutants.rs",
    skip_untap_id = "skip_untap_id.rs",
    snapshot = "snapshot.rs",
    stand_in_names = "stand_in_names.rs",
    tap_own_mutant = "tap_own_mutant.rs",
    template = "template.rs",
    trig_faces = "trig_faces.rs",
    until_return_id = "until_return_id.rs",
    vizier = "vizier.rs",
    vizier_aliases = "vizier_aliases.rs",
    vizier_answers = "vizier_answers.rs",
    vizier_assign = "vizier_assign.rs",
    vizier_autopay_helpers = "vizier_autopay_helpers.rs",
    vizier_cast_forms = "vizier_cast_forms.rs",
    vizier_choice = "vizier_choice.rs",
    vizier_costs = "vizier_costs.rs",
    vizier_discards = "vizier_discards.rs",
    vizier_drive = "vizier_drive.rs",
    vizier_library = "vizier_library.rs",
    vizier_observe = "vizier_observe.rs",
    vizier_payment = "vizier_payment.rs",
    vizier_pick_lists = "vizier_pick_lists.rs",
    vizier_picks = "vizier_picks.rs",
    vizier_pool = "vizier_pool.rs",
    vizier_producing = "vizier_producing.rs",
    vizier_rng = "vizier_rng.rs",
    vizier_settle = "vizier_settle.rs",
    vizier_special = "vizier_special.rs",
    vizier_state = "vizier_state.rs",
    vizier_tokens = "vizier_tokens.rs",
    word_claims = "word_claims.rs",
}
