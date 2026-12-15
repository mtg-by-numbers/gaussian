//! `gx-bench::suite`: the bench suite, its registry and its errors.
//!
//! Each bench is a plain function: it builds its setup, then runs its
//! measured body `n` times under an armed checking allocator and returns
//! the allocation count. A driver runs it at two counts and differences
//! the counter, `(I(n_large) - I(n_small)) / (n_large - n_small)`, so setup
//! cancels (14 "Flow: one batch measurement").
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use core::fmt::Debug;

use crate::transition::{n2, n4, n8};

/// A bench that stopped: where, and the engine's error.
#[derive(Debug)]
pub struct Error {
    /// The bench step that failed.
    pub at: &'static str,
    /// The error's debug text (built only on failure).
    pub what: String,
}

impl Error {
    /// A mapper for `map_err`: the error's debug text at `at`.
    pub fn of<E: Debug>(at: &'static str) -> impl FnOnce(E) -> Error {
        move |e| Error {
            at,
            what: format!("{e:?}"),
        }
    }

    /// An unexpected outcome at `at`.
    pub fn at(at: &'static str, what: impl Debug) -> Error {
        Error {
            at,
            what: format!("{what:?}"),
        }
    }
}

/// What a measured body did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// Allocations the armed checking allocator saw in the body.
    pub allocs: u32,
    /// Bytes the bench names per unit (a fork's copy), else 0.
    pub bytes: u64,
    /// A count the bench checks its work by (restarts, choices, decisions,
    /// actions); see each bench.
    pub work: u64,
}

/// One bench of the suite.
#[derive(Clone, Copy)]
pub struct Bench {
    /// Its name.
    pub name: &'static str,
    /// Seat count of its layout.
    pub seats: u8,
    /// Divisor from one body iteration to the reported unit (events per
    /// undo cycle), else 1.
    pub per: u32,
    /// What one reported unit is.
    pub unit: &'static str,
    /// The bench: setup, then `n` measured iterations.
    pub run: fn(u64) -> Result<Run, Error>,
    /// `waiting`: what it needs that is not built, else empty.
    pub waiting: &'static str,
}

macro_rules! rows {
    ($m:ident, $seats:literal, $real_waiting:literal) => {
        [
            Bench { name: "transition", seats: $seats, per: 1, unit: "apply + step to the next decision, all seats pass", run: $m::transition, waiting: "" },
            Bench { name: "cast_resolve", seats: $seats, per: 1, unit: "cast with a target, all pass, resolved (incl. one restore copy)", run: $m::cast_resolve, waiting: "" },
            Bench { name: "trigger_wipe", seats: $seats, per: 1, unit: "10 creatures per seat destroyed in one batch, 1 watcher per seat (9 triggers per seat), all placed APNAP (incl. one restore copy)", run: $m::trigger_wipe, waiting: "" },
            Bench { name: "trigger_wipe4", seats: $seats, per: 1, unit: "the same wipe with 4 watchers per seat (36 triggers per seat)", run: $m::trigger_wipe4, waiting: "" },
            Bench { name: "replace_choice", seats: $seats, per: 1, unit: "a draw meeting two replacements and a choice", run: $m::replace_choice, waiting: "" },
            Bench { name: "fork", seats: $seats, per: 1, unit: "copy store + derived to a second buffer", run: $m::fork, waiting: "" },
            Bench { name: "search_mark", seats: $seats, per: 1, unit: "action tried: mark, apply to the next decision, rollback", run: $m::search_mark, waiting: "" },
            Bench { name: "search_fork", seats: $seats, per: 1, unit: "action tried: fork, apply to the next decision, discard", run: $m::search_fork, waiting: "" },
            Bench { name: "undo_1", seats: $seats, per: 1, unit: "event under a mark, k = 1 (mark + emit + rollback)", run: $m::undo_1, waiting: "" },
            Bench { name: "undo_16", seats: $seats, per: 16, unit: "event under a mark, k = 16", run: $m::undo_16, waiting: "" },
            Bench { name: "undo_256", seats: $seats, per: 256, unit: "event under a mark, k = 256", run: $m::undo_256, waiting: "" },
            Bench { name: "derive_dirty1", seats: $seats, per: 1, unit: "Tap one of 10 creatures per seat, pull chars", run: $m::derive_dirty1, waiting: "" },
            Bench { name: "derive_full", seats: $seats, per: 1, unit: "derived zeroed, full pull of chars (and ce)", run: $m::derive_full, waiting: "" },
            Bench { name: "legal", seats: $seats, per: 1, unit: "enumerate the legal list at a main-phase priority", run: $m::legal, waiting: "" },
            Bench { name: "blob", seats: $seats, per: 1, unit: "encode + decode the state blob", run: $m::blob, waiting: "" },
            Bench { name: "real_game", seats: $seats, per: 1, unit: "one posed decision of a four-seat game of real cards (policy, apply, step); skips with no release", run: $m::real_game, waiting: $real_waiting },
            Bench { name: "search_sim_d0_mark", seats: $seats, per: 1, unit: "one search sim at D = 0 from a real-game root: mark the root, apply, roll out, read the leaf, roll back, re-pose; skips with no release", run: $m::search_sim_d0_mark, waiting: $real_waiting },
            Bench { name: "search_sim_d0_fork", seats: $seats, per: 1, unit: "one search sim at D = 0 from a real-game root: fork the root, apply, roll out, read the leaf, discard; skips with no release", run: $m::search_sim_d0_fork, waiting: $real_waiting },
            Bench { name: "search_sim_d8_mark", seats: $seats, per: 1, unit: "one search sim at D = 8 from a real-game root: mark the root, apply, roll out, read the leaf, roll back, re-pose; skips with no release", run: $m::search_sim_d8_mark, waiting: $real_waiting },
            Bench { name: "search_sim_d8_fork", seats: $seats, per: 1, unit: "one search sim at D = 8 from a real-game root: fork the root, apply, roll out, read the leaf, discard; skips with no release", run: $m::search_sim_d8_fork, waiting: $real_waiting },
            Bench { name: "search_sim_d32_mark", seats: $seats, per: 1, unit: "one search sim at D = 32 from a real-game root: mark the root, apply, roll out, read the leaf, roll back, re-pose; skips with no release", run: $m::search_sim_d32_mark, waiting: $real_waiting },
            Bench { name: "search_sim_d32_fork", seats: $seats, per: 1, unit: "one search sim at D = 32 from a real-game root: fork the root, apply, roll out, read the leaf, discard; skips with no release", run: $m::search_sim_d32_fork, waiting: $real_waiting },
            Bench { name: "real_game_autopay", seats: $seats, per: 1, unit: "one posed decision of the same real-card game with automatic payment (no mana window); skips with no release", run: $m::real_game_autopay, waiting: $real_waiting },
            Bench { name: "real_cmdr_game", seats: $seats, per: 1, unit: "one posed decision of the four-seat Commander game of real cards from a fixed Commander deck list (policy, apply, step; recorded); skips with no release", run: $m::real_cmdr_game, waiting: $real_waiting },
            Bench { name: "real_cmdr_whole", seats: $seats, per: 1, unit: "one four-seat Commander game of real cards from reset to its end (setup, deal, policy, apply, step); skips with no release", run: crate::whole_game::run::<$seats>, waiting: $real_waiting },
            Bench { name: "search_sim_d0_mark_autopay", seats: $seats, per: 1, unit: "one search sim at D = 0 with automatic payment: mark the root, apply, roll out, read the leaf, roll back, re-pose; skips with no release", run: $m::search_sim_d0_mark_autopay, waiting: $real_waiting },
            Bench { name: "search_sim_d0_fork_autopay", seats: $seats, per: 1, unit: "one search sim at D = 0 with automatic payment: fork the root, apply, roll out, read the leaf, discard; skips with no release", run: $m::search_sim_d0_fork_autopay, waiting: $real_waiting },
            Bench { name: "search_sim_d8_mark_autopay", seats: $seats, per: 1, unit: "one search sim at D = 8 with automatic payment: mark the root, apply, roll out, read the leaf, roll back, re-pose; skips with no release", run: $m::search_sim_d8_mark_autopay, waiting: $real_waiting },
            Bench { name: "search_sim_d8_fork_autopay", seats: $seats, per: 1, unit: "one search sim at D = 8 with automatic payment: fork the root, apply, roll out, read the leaf, discard; skips with no release", run: $m::search_sim_d8_fork_autopay, waiting: $real_waiting },
            Bench { name: "search_sim_d32_mark_autopay", seats: $seats, per: 1, unit: "one search sim at D = 32 with automatic payment: mark the root, apply, roll out, read the leaf, roll back, re-pose; skips with no release", run: $m::search_sim_d32_mark_autopay, waiting: $real_waiting },
            Bench { name: "search_sim_d32_fork_autopay", seats: $seats, per: 1, unit: "one search sim at D = 32 with automatic payment: fork the root, apply, roll out, read the leaf, discard; skips with no release", run: $m::search_sim_d32_fork_autopay, waiting: $real_waiting },
        ]
    };
}

// The two-seat layout's rows (#3566, part of #3563): the rows of `rows!` that
// need no real-card deck (those are four-seat decks; #3572 adds them), and the
// statics rows. Report-only: registered in `all()`, in no gate row.
static N2: [Bench; 19] = [
    Bench {
        name: "transition",
        seats: 2,
        per: 1,
        unit: "apply + step to the next decision, all seats pass",
        run: n2::transition,
        waiting: "",
    },
    Bench {
        name: "cast_resolve",
        seats: 2,
        per: 1,
        unit: "cast with a target, all pass, resolved (incl. one restore copy)",
        run: n2::cast_resolve,
        waiting: "",
    },
    Bench {
        name: "trigger_wipe",
        seats: 2,
        per: 1,
        unit: "10 creatures per seat destroyed in one batch, 1 watcher per seat (9 triggers per seat), all placed APNAP (incl. one restore copy)",
        run: n2::trigger_wipe,
        waiting: "",
    },
    Bench {
        name: "trigger_wipe4",
        seats: 2,
        per: 1,
        unit: "the same wipe with 4 watchers per seat (36 triggers per seat)",
        run: n2::trigger_wipe4,
        waiting: "",
    },
    Bench {
        name: "replace_choice",
        seats: 2,
        per: 1,
        unit: "a draw meeting two replacements and a choice",
        run: n2::replace_choice,
        waiting: "",
    },
    Bench {
        name: "fork",
        seats: 2,
        per: 1,
        unit: "copy store + derived to a second buffer",
        run: n2::fork,
        waiting: "",
    },
    Bench {
        name: "search_mark",
        seats: 2,
        per: 1,
        unit: "action tried: mark, apply to the next decision, rollback",
        run: n2::search_mark,
        waiting: "",
    },
    Bench {
        name: "search_fork",
        seats: 2,
        per: 1,
        unit: "action tried: fork, apply to the next decision, discard",
        run: n2::search_fork,
        waiting: "",
    },
    Bench {
        name: "undo_1",
        seats: 2,
        per: 1,
        unit: "event under a mark, k = 1 (mark + emit + rollback)",
        run: n2::undo_1,
        waiting: "",
    },
    Bench {
        name: "undo_16",
        seats: 2,
        per: 16,
        unit: "event under a mark, k = 16",
        run: n2::undo_16,
        waiting: "",
    },
    Bench {
        name: "undo_256",
        seats: 2,
        per: 256,
        unit: "event under a mark, k = 256",
        run: n2::undo_256,
        waiting: "",
    },
    Bench {
        name: "derive_dirty1",
        seats: 2,
        per: 1,
        unit: "Tap one of 10 creatures per seat, pull chars",
        run: n2::derive_dirty1,
        waiting: "",
    },
    Bench {
        name: "derive_full",
        seats: 2,
        per: 1,
        unit: "derived zeroed, full pull of chars (and ce)",
        run: n2::derive_full,
        waiting: "",
    },
    Bench {
        name: "legal",
        seats: 2,
        per: 1,
        unit: "enumerate the legal list at a main-phase priority",
        run: n2::legal,
        waiting: "",
    },
    Bench {
        name: "blob",
        seats: 2,
        per: 1,
        unit: "encode + decode the state blob",
        run: n2::blob,
        waiting: "",
    },
    Bench {
        name: "statics_dirty1",
        seats: 2,
        per: 1,
        unit: "Tap one of 10 creatures per seat under an anthem, a lord and an attached pump, pull chars",
        run: n2::statics_dirty1,
        waiting: "",
    },
    Bench {
        name: "statics_dirty2",
        seats: 2,
        per: 1,
        unit: "A +1/+1 counter on and off the anthem's permanent, a static's source, under the same board, pull chars",
        run: n2::statics_dirty2,
        waiting: "",
    },
    Bench {
        name: "repl_counter_source",
        seats: 2,
        per: 1,
        unit: "A +1/+1 counter on and off a permanent holding a replacement entry, pull repl_index",
        run: n2::repl_counter_source,
        waiting: "",
    },
    Bench {
        name: "granted_marks",
        seats: 2,
        per: 1,
        unit: "A +1/+1 counter on and off one of twenty creatures that hold two granted abilities each after a hush, pull chars",
        run: n2::granted_marks,
        waiting: "",
    },
];

static N4: [Bench; 31] = rows!(n4, 4, "");
static N8: [Bench; 31] = rows!(n8, 8, "four-seat decks only");

// The scaling benches at their base point (docs/bench/scaling.md): four or
// eight seats, 10 vanilla creatures per seat. `tools/bench/scale.py` sweeps
// them through `gx-bench --scale`; they are not in `all()`, so the
// committed baseline and its comparison never run them.
macro_rules! scale_rows {
    ($m:ident, $seats:literal) => {
        [
            Bench {
                name: "scale_restore",
                seats: $seats,
                per: 1,
                unit: "restore the scaling base position (copy store and derived)",
                run: $m::scale_restore,
                waiting: "",
            },
            Bench {
                name: "scale_pass",
                seats: $seats,
                per: 1,
                unit: "restore, then the seat with priority passes (apply to the next decision)",
                run: $m::scale_pass,
                waiting: "",
            },
            Bench {
                name: "scale_turn",
                seats: $seats,
                per: 1,
                unit: "one posed decision of a pass-only walk from the scaling base",
                run: $m::scale_turn,
                waiting: "",
            },
            Bench {
                name: "scale_tap",
                seats: $seats,
                per: 1,
                unit: "restore, tap one creature, re-pose the decision",
                run: $m::scale_tap,
                waiting: "",
            },
            Bench {
                name: "scale_anthem",
                seats: $seats,
                per: 1,
                unit: "restore, an anthem enters, re-pose the decision",
                run: $m::scale_anthem,
                waiting: "",
            },
            Bench {
                name: "scale_enter",
                seats: $seats,
                per: 1,
                unit: "restore, a creature enters, the trigger hook runs, re-pose",
                run: $m::scale_enter,
                waiting: "",
            },
            Bench {
                name: "scale_legal",
                seats: $seats,
                per: 1,
                unit: "enumerate the legal list at the scaling base",
                run: $m::scale_legal,
                waiting: "",
            },
            Bench {
                name: "scale_layers",
                seats: $seats,
                per: 1,
                unit: "restore, 8 anthems and a set-power static enter, re-pose",
                run: $m::scale_layers,
                waiting: "",
            },
            Bench {
                name: "scale_act_clear",
                seats: $seats,
                per: 64,
                unit: "per event, through act",
                run: $m::scale_act_clear,
                waiting: "",
            },
            Bench {
                name: "scale_emit_clear",
                seats: $seats,
                per: 64,
                unit: "per event, emit only",
                run: $m::scale_emit_clear,
                waiting: "",
            },
            Bench {
                name: "scale_combat",
                seats: $seats,
                per: 1,
                unit: "restore, one 10 against 10 combat (attack, block, damage), re-pose",
                run: $m::scale_combat,
                waiting: "",
            },
        ]
    };
}

static S4: [Bench; 11] = scale_rows!(n4, 4);
static S8: [Bench; 11] = scale_rows!(n8, 8);

// Report-only policy-cost benches at four seats: each baseline paired with a
// `Replay` row over the same recorded four-seat Commander game, outside
// `all()` and the committed baseline (`docs/hld/26-policies.md`).
static P4: [Bench; 8] = [
    Bench {
        name: "policy_first",
        seats: 4,
        per: 1,
        unit: "one four-seat Commander game with policy first through gx_policy::answer; skips with no release",
        run: crate::policy_cost::policy_first,
        waiting: "",
    },
    Bench {
        name: "policy_first_replay",
        seats: 4,
        per: 1,
        unit: "the same Commander game with Replay of first's recorded answers; skips with no release",
        run: crate::policy_cost::policy_first_replay,
        waiting: "",
    },
    Bench {
        name: "policy_random",
        seats: 4,
        per: 1,
        unit: "one four-seat Commander game with policy random through gx_policy::answer; skips with no release",
        run: crate::policy_cost::policy_random,
        waiting: "",
    },
    Bench {
        name: "policy_random_replay",
        seats: 4,
        per: 1,
        unit: "the same Commander game with Replay of random's recorded answers; skips with no release",
        run: crate::policy_cost::policy_random_replay,
        waiting: "",
    },
    Bench {
        name: "policy_fixed",
        seats: 4,
        per: 1,
        unit: "one four-seat Commander game with policy fixed through gx_policy::answer; skips with no release",
        run: crate::policy_cost::policy_fixed,
        waiting: "",
    },
    Bench {
        name: "policy_fixed_replay",
        seats: 4,
        per: 1,
        unit: "the same Commander game with Replay of fixed's recorded answers; skips with no release",
        run: crate::policy_cost::policy_fixed_replay,
        waiting: "",
    },
    Bench {
        name: "policy_heuristic",
        seats: 4,
        per: 1,
        unit: "one four-seat Commander game with policy heuristic through gx_policy::answer; skips with no release",
        run: crate::policy_cost::policy_heuristic,
        waiting: "",
    },
    Bench {
        name: "policy_heuristic_replay",
        seats: 4,
        per: 1,
        unit: "the same Commander game with Replay of heuristic's recorded answers; skips with no release",
        run: crate::policy_cost::policy_heuristic_replay,
        waiting: "",
    },
];

static STATICS4: [Bench; 4] = [
    Bench {
        name: "statics_dirty1",
        seats: 4,
        per: 1,
        unit: "Tap one of 10 creatures per seat under an anthem, a lord and an attached pump, pull chars",
        run: n4::statics_dirty1,
        waiting: "",
    },
    Bench {
        name: "statics_dirty2",
        seats: 4,
        per: 1,
        unit: "A +1/+1 counter on and off the anthem's permanent, a static's source, under the same board, pull chars",
        run: n4::statics_dirty2,
        waiting: "",
    },
    Bench {
        name: "repl_counter_source",
        seats: 4,
        per: 1,
        unit: "A +1/+1 counter on and off a permanent holding a replacement entry, pull repl_index",
        run: n4::repl_counter_source,
        waiting: "",
    },
    Bench {
        name: "granted_marks",
        seats: 4,
        per: 1,
        unit: "A +1/+1 counter on and off one of twenty creatures that hold two granted abilities each after a hush, pull chars",
        run: n4::granted_marks,
        waiting: "",
    },
];

// The departure bench at four seats (`crates/gx-bench/src/leave.rs`, #466):
// report-only, registered in `all()` and in no gate row (owner decision A27).
static LEAVE4: [Bench; 1] = [Bench {
    name: "leave",
    seats: 4,
    per: 1,
    unit: "restore a four-seat board (one stolen and one lent permanent), then one seat concedes (CR 800.4a)",
    run: n4::leave,
    waiting: "",
}];

// The Commander-rooted search sim at four seats: `search_sim.rs`'s definition
// over roots of the four-seat Commander game (`crates/gx-bench/src/search_sim_cmdr.rs`),
// where the activated-ability listing is half of a decision instead of 7% of
// one. Report-only: registered in `all()` so `tools/bench/run.py` can measure
// them, but in no gate row and outside the committed baseline. Depth 48
// reaches the measured four-seat leaf depth (44 engine decisions with
// opponents in the tree).
static SIM4: [Bench; 6] = [
    Bench {
        name: "search_sim_cmdr_d8_mark",
        seats: 4,
        per: 1,
        unit: "one search sim at D = 8 from a four-seat Commander root: mark the root, apply, roll out, read the leaf, roll back, re-pose; skips with no release",
        run: n4::search_sim_cmdr_d8_mark,
        waiting: "",
    },
    Bench {
        name: "search_sim_cmdr_d8_fork",
        seats: 4,
        per: 1,
        unit: "one search sim at D = 8 from a four-seat Commander root: fork the root, apply, roll out, read the leaf, discard; skips with no release",
        run: n4::search_sim_cmdr_d8_fork,
        waiting: "",
    },
    Bench {
        name: "search_sim_cmdr_d32_mark",
        seats: 4,
        per: 1,
        unit: "one search sim at D = 32 from a four-seat Commander root: mark the root, apply, roll out, read the leaf, roll back, re-pose; skips with no release",
        run: n4::search_sim_cmdr_d32_mark,
        waiting: "",
    },
    Bench {
        name: "search_sim_cmdr_d32_fork",
        seats: 4,
        per: 1,
        unit: "one search sim at D = 32 from a four-seat Commander root: fork the root, apply, roll out, read the leaf, discard; skips with no release",
        run: n4::search_sim_cmdr_d32_fork,
        waiting: "",
    },
    Bench {
        name: "search_sim_cmdr_d48_mark",
        seats: 4,
        per: 1,
        unit: "one search sim at D = 48 from a four-seat Commander root: mark the root, apply, roll out, read the leaf, roll back, re-pose; skips with no release",
        run: n4::search_sim_cmdr_d48_mark,
        waiting: "",
    },
    Bench {
        name: "search_sim_cmdr_d48_fork",
        seats: 4,
        per: 1,
        unit: "one search sim at D = 48 from a four-seat Commander root: fork the root, apply, roll out, read the leaf, discard; skips with no release",
        run: n4::search_sim_cmdr_d48_fork,
        waiting: "",
    },
];

// The tree at a simulation budget, over roots of the four-seat Commander game
// (`crates/gx-bench/src/search_tree.rs`): one searched decision at 64, 100 and
// 400 simulations, and the determinised world every simulation pays first.
// The root game is the sim's, answered by `Heuristic` (D-SR4) rather than
// `Fixed`, so the decision is measured in the game search plays. Report-only:
// registered in `all()` so `tools/bench/run.py` can measure them, but in no
// gate row and outside the committed baseline.
static TREE4: [Bench; 7] = [
    Bench {
        name: "search_tree_cmdr_s64",
        seats: 4,
        per: 1,
        unit: "one searched decision at 64 simulations from a four-seat Commander root (the tree built once, outside the unit); skips with no release",
        run: n4::search_tree_cmdr_s64,
        waiting: "",
    },
    Bench {
        name: "search_tree_cmdr_s100",
        seats: 4,
        per: 1,
        unit: "one searched decision at 100 simulations from a four-seat Commander root (the tree built once, outside the unit); skips with no release",
        run: n4::search_tree_cmdr_s100,
        waiting: "",
    },
    Bench {
        name: "search_tree_cmdr_s100_held8",
        seats: 4,
        per: 1,
        unit: "one searched decision at 100 simulations and held worlds 8 from a four-seat Commander root (the tree built once, outside the unit); skips with no release",
        run: n4::search_tree_cmdr_s100_held8,
        waiting: "",
    },
    Bench {
        name: "search_tree_cmdr_s400",
        seats: 4,
        per: 1,
        unit: "one searched decision at 400 simulations from a four-seat Commander root (the tree built once, outside the unit); skips with no release",
        run: n4::search_tree_cmdr_s400,
        waiting: "",
    },
    Bench {
        name: "search_redeal_cmdr",
        seats: 4,
        per: 1,
        unit: "one determinised world of a four-seat Commander root (the redeal every simulation of every budget pays first); skips with no release",
        run: n4::search_redeal_cmdr,
        waiting: "",
    },
    Bench {
        name: "search_tree_cmdr_s100_skip",
        seats: 4,
        per: 1,
        unit: "one searched decision at 100 simulations with skip_pass from a four-seat Commander root (the tree built once, outside the unit); skips with no release",
        run: n4::search_tree_cmdr_s100_skip,
        waiting: "",
    },
    Bench {
        name: "search_tree_cmdr_s100_opp0",
        seats: 4,
        per: 1,
        unit: "one searched decision at 100 simulations with opponents' nodes off from a four-seat Commander root (the tree built once, outside the unit); skips with no release",
        run: n4::search_tree_cmdr_s100_opp0,
        waiting: "",
    },
];

// The Commander table set (`crates/gx-bench/src/cmdr_set.rs`): whole games of
// pinned deck lists, one table per mechanic profile. Report-only: in no gate row.
static CMDR4: [Bench; 2] = [
    Bench {
        name: "cmdr_mix",
        seats: 4,
        per: 1,
        unit: "three whole games of the four M1 decks, one a seat: hbot's kept answers replayed; skips with no release",
        run: crate::cmdr_set::run::<0>,
        waiting: "",
    },
    Bench {
        name: "cmdr_tokens",
        seats: 4,
        per: 1,
        unit: "three whole games of one token deck at every seat: hbot's kept answers replayed; skips with no release",
        run: crate::cmdr_set::run::<1>,
        waiting: "",
    },
];

/// Every bench at four seats, then at eight, then the two-seat rows.
pub fn all() -> impl Iterator<Item = &'static Bench> {
    N4.iter()
        .chain(SIM4.iter())
        .chain(TREE4.iter())
        .chain(STATICS4.iter())
        .chain(LEAVE4.iter())
        .chain(CMDR4.iter())
        .chain(N8.iter())
        .chain(N2.iter())
}

/// The scaling benches at their base point, four seats then eight (not in
/// [`all`]: report-only, outside the baseline).
pub fn scaling() -> impl Iterator<Item = &'static Bench> {
    S4.iter().chain(S8.iter())
}

/// The policy-cost benches at four seats (not in [`all`]: report-only,
/// outside the baseline).
pub fn policy_cost() -> impl Iterator<Item = &'static Bench> {
    P4.iter()
}

/// The bench `name` at `seats`, from [`all`], [`scaling`] or [`policy_cost`].
pub fn find(name: &str, seats: u8) -> Option<&'static Bench> {
    all()
        .chain(scaling())
        .chain(policy_cost())
        .find(|b| b.name == name && b.seats == seats)
}
