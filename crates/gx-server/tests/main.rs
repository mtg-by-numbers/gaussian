//! Every integration test of `gx-server`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-server --test tests <name>::`). A new file gets its line below, in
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
    asker_source = "asker_source.rs",
    bot_mana = "bot_mana.rs",
    chain = "chain.rs",
    choose_bounds = "choose_bounds.rs",
    choose_operand_kind = "choose_operand_kind.rs",
    choose_own = "choose_own.rs",
    clairvoyant_refused = "clairvoyant_refused.rs",
    concede_deferred = "concede_deferred.rs",
    convoke_operand = "convoke_operand.rs",
    deal_concede = "deal_concede.rs",
    decl_order = "decl_order.rs",
    decl_order_block = "decl_order_block.rs",
    departed_source = "departed_source.rs",
    face_down_wire = "face_down_wire.rs",
    fx_session = "fx_session.rs",
    hello_deadline = "hello_deadline.rs",
    hidden_numbers = "hidden_numbers.rs",
    hidden_questions = "hidden_questions.rs",
    land_permits_told = "land_permits_told.rs",
    limits = "limits.rs",
    lobby = "lobby.rs",
    lobby_cmdr = "lobby_cmdr.rs",
    lobby_create = "lobby_create.rs",
    net_panic = "net_panic.rs",
    no_room = "no_room.rs",
    policy_native = "policy_native.rs",
    record = "record.rs",
    restricted_mana_owed = "restricted_mana_owed.rs",
    review_7947 = "review_7947.rs",
    review_7947_r2 = "review_7947_r2.rs",
    review_7947_r3 = "review_7947_r3.rs",
    round_picks_ask = "round_picks_ask.rs",
    sbagent_choice = "sbagent_choice.rs",
    sbagent_wire = "sbagent_wire.rs",
    search_seat = "search_seat.rs",
    seats = "seats.rs",
    seats_autopay = "seats_autopay.rs",
    seed_u64 = "seed_u64.rs",
    session = "session.rs",
    session_life = "session_life.rs",
    shadow_belief = "shadow_belief.rs",
    shadow_bridge_fixes = "shadow_bridge_fixes.rs",
    shadow_bridge_upstream = "shadow_bridge_upstream.rs",
    shadow_choice_eval = "shadow_choice_eval.rs",
    shadow_fidelity = "shadow_fidelity.rs",
    shadow_known = "shadow_known.rs",
    shadow_multidet = "shadow_multidet.rs",
    shadow_no_leak = "shadow_no_leak.rs",
    shadow_obs_fidelity = "shadow_obs_fidelity.rs",
    shadow_prog = "shadow_prog.rs",
    shadow_search = "shadow_search.rs",
    shadow_shields = "shadow_shields.rs",
    shadow_stage = "shadow_stage.rs",
    soak = "soak.rs",
    spellbench_combat = "spellbench_combat.rs",
    spellbench_core = "spellbench_core.rs",
    spellbench_ndjson = "spellbench_ndjson.rs",
    tcp_game = "tcp_game.rs",
    view_facts = "view_facts.rs",
    w11_deal = "w11_deal.rs",
    watch = "watch.rs",
    wire_golden = "wire_golden.rs",
}
