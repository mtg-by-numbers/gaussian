//! Every integration test of `gx-state`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-state --test tests <name>::`). A new file gets its line below, in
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
    act_kind_ids = "act_kind_ids.rs",
    attach_fold = "attach_fold.rs",
    bare_savepoint = "bare_savepoint.rs",
    ce_live_counts = "ce_live_counts.rs",
    chars_summary = "chars_summary.rs",
    combat_folds = "combat_folds.rs",
    damaged_count = "damaged_count.rs",
    defending_seat = "defending_seat.rs",
    emit_atomic = "emit_atomic.rs",
    emit_control = "emit_control.rs",
    emit_control_path = "emit_control_path.rs",
    emit_folds = "emit_folds.rs",
    emit_review = "emit_review.rs",
    event_catalogue = "event_catalogue.rs",
    face_stamps = "face_stamps.rs",
    facts_copy_pop = "facts_copy_pop.rs",
    facts_lki = "facts_lki.rs",
    facts_registry = "facts_registry.rs",
    facts_word = "facts_word.rs",
    fork_cost = "fork_cost.rs",
    free_scan = "free_scan.rs",
    fx10_resolves = "fx10_resolves.rs",
    fx11_leave_lki = "fx11_leave_lki.rs",
    fx8_combat_rows = "fx8_combat_rows.rs",
    fx8_copies = "fx8_copies.rs",
    fx8_trigger_put = "fx8_trigger_put.rs",
    fx8_turn_begin = "fx8_turn_begin.rs",
    fx_seat_leaves = "fx_seat_leaves.rs",
    fx_shield = "fx_shield.rs",
    fx_state_folds = "fx_state_folds.rs",
    r#gen = "gen.rs",
    group_lki = "group_lki.rs",
    group_lki_ceiling = "group_lki_ceiling.rs",
    group_lki_unique = "group_lki_unique.rs",
    journal_marks = "journal_marks.rs",
    kind_headroom = "kind_headroom.rs",
    layout_records = "layout_records.rs",
    layout_store = "layout_store.rs",
    left_rows = "left_rows.rs",
    library_random_bottom_order = "library_random_bottom_order.rs",
    lki_counters = "lki_counters.rs",
    lki_kept = "lki_kept.rs",
    lki_refs_journal = "lki_refs_journal.rs",
    lki_share = "lki_share.rs",
    lki_wipe_journal = "lki_wipe_journal.rs",
    mark_nesting = "mark_nesting.rs",
    mark_savepoint_and_link_reclaim = "mark_savepoint_and_link_reclaim.rs",
    mark_source_bit = "mark_source_bit.rs",
    meld_pile = "meld_pile.rs",
    memo_records = "memo_records.rs",
    monstrous = "monstrous.rs",
    mutant_switch = "mutant_switch.rs",
    patch_pool = "patch_pool.rs",
    pending_full = "pending_full.rs",
    player_control_sight = "player_control_sight.rs",
    push_spell_damaged = "push_spell_damaged.rs",
    reselect_attack_fold = "reselect_attack_fold.rs",
    review_fixc = "review_fixc.rs",
    rng_replay = "rng_replay.rs",
    rollback_walk = "rollback_walk.rs",
    savepoint = "savepoint.rs",
    set_lki = "set_lki.rs",
    set_sweep = "set_sweep.rs",
    shield_use_journal = "shield_use_journal.rs",
    slot_high = "slot_high.rs",
    smoke = "smoke.rs",
    source_lki = "source_lki.rs",
    spell_image = "spell_image.rs",
    stack_ability_counters_emit = "stack_ability_counters_emit.rs",
    staged_kind_mask = "staged_kind_mask.rs",
    staged_shuffle = "staged_shuffle.rs",
    store_header = "store_header.rs",
    store_objref = "store_objref.rs",
    store_rng = "store_rng.rs",
    store_worst_cases = "store_worst_cases.rs",
    target_lki = "target_lki.rs",
    trigger_limit_stamp = "trigger_limit_stamp.rs",
    turn_tallies = "turn_tallies.rs",
    undo_game_end = "undo_game_end.rs",
    undo_record = "undo_record.rs",
    undo_rollback = "undo_rollback.rs",
    w9_lki_find = "w9_lki_find.rs",
    write_sets = "write_sets.rs",
    zone_move = "zone_move.rs",
}
