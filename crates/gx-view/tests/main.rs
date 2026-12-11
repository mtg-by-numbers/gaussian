//! Every integration test of `gx-view`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-view --test tests <name>::`). A new file gets its line below, in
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
    act_sets_oracle = "act_sets_oracle.rs",
    adopt_rows = "adopt_rows.rs",
    animate_subtype_order = "animate_subtype_order.rs",
    attach_views = "attach_views.rs",
    attached_host = "attached_host.rs",
    cant_untap = "cant_untap.rs",
    cda_count = "cda_count.rs",
    cda_count_walk = "cda_count_walk.rs",
    ce_compare_reach = "ce_compare_reach.rs",
    ce_durations = "ce_durations.rs",
    ce_widen_sets = "ce_widen_sets.rs",
    chars_high_water = "chars_high_water.rs",
    chars_layer6_dependency = "chars_layer6_dependency.rs",
    choosable_names = "choosable_names.rs",
    commander_mv_pump = "commander_mv_pump.rs",
    control_departed_seat = "control_departed_seat.rs",
    control_reach_header = "control_reach_header.rs",
    controls_at_least_dependency = "controls_at_least_dependency.rs",
    copy_abilities = "copy_abilities.rs",
    counted_statics = "counted_statics.rs",
    counted_subtype_extra = "counted_subtype_extra.rs",
    counter_quiet = "counter_quiet.rs",
    counter_repl_quiet = "counter_repl_quiet.rs",
    dep_loop_preemption = "dep_loop_preemption.rs",
    derive_fixes = "derive_fixes.rs",
    dynamic_quiet = "dynamic_quiet.rs",
    dynamic_static_conds = "dynamic_static_conds.rs",
    enchant_filter = "enchant_filter.rs",
    face_mech_byte = "face_mech_byte.rs",
    features = "features.rs",
    fx8_refresh_stall = "fx8_refresh_stall.rs",
    granted_protection = "granted_protection.rs",
    granted_triggers = "granted_triggers.rs",
    has_statics = "has_statics.rs",
    host_matches_static = "host_matches_static.rs",
    host_monarch_static = "host_monarch_static.rs",
    incremental_attach = "incremental_attach.rs",
    incremental_oracle = "incremental_oracle.rs",
    is_fresh_dynamic = "is_fresh_dynamic.rs",
    layer2_dependency = "layer2_dependency.rs",
    layer4_dependency = "layer4_dependency.rs",
    layer5_dependency = "layer5_dependency.rs",
    layer6_dependency = "layer6_dependency.rs",
    layer6_keyword_filter = "layer6_keyword_filter.rs",
    layer6_trace = "layer6_trace.rs",
    layer7_dependency = "layer7_dependency.rs",
    layer_review = "layer_review.rs",
    layer_walk = "layer_walk.rs",
    layout_codes = "layout_codes.rs",
    linked_static = "linked_static.rs",
    live_links = "live_links.rs",
    max_speed = "max_speed.rs",
    meld_chars = "meld_chars.rs",
    monarch_static = "monarch_static.rs",
    owed_sets = "owed_sets.rs",
    program_forward = "program_forward.rs",
    program_repl_defs = "program_repl_defs.rs",
    prototype_abilities = "prototype_abilities.rs",
    refresh_stall = "refresh_stall.rs",
    remove_all_reach = "remove_all_reach.rs",
    repl_cant_lose = "repl_cant_lose.rs",
    repl_cant_win = "repl_cant_win.rs",
    repl_index_edges = "repl_index_edges.rs",
    review_fixc = "review_fixc.rs",
    role_sba_stale = "role_sba_stale.rs",
    rollback_catalogue = "rollback_catalogue.rs",
    rollback_oracle = "rollback_oracle.rs",
    sba_attach_face = "sba_attach_face.rs",
    sba_cand = "sba_cand.rs",
    sba_legend_skip = "sba_legend_skip.rs",
    sba_marks_fresh = "sba_marks_fresh.rs",
    smoke = "smoke.rs",
    stack_ability_counters_pt = "stack_ability_counters_pt.rs",
    static_filters = "static_filters.rs",
    stub_ids = "stub_ids.rs",
    subtype_set_changeling = "subtype_set_changeling.rs",
    subtypes = "subtypes.rs",
    trig_counters = "trig_counters.rs",
    types_reached_same_effect = "types_reached_same_effect.rs",
    views_rebuild_w6 = "views_rebuild_w6.rs",
    w9_ce_quiet = "w9_ce_quiet.rs",
    w9_counted_gone = "w9_counted_gone.rs",
    w9_repl_build = "w9_repl_build.rs",
    w9_trig_rows = "w9_trig_rows.rs",
}
