// group: AnyNumberRun + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::any_number_run`: the wrong engines of an "any
//! number of target" or "up to X target" word held as a run word past the eight places
//! (CR 601.2c, 115.1d; `gx_core::control::cast::run`, Part of #4344).

group! {
    AnyNumberRun;
    /// An "any number of target" run word stops at the eight places the spread had:
    /// a ninth target is never offered (CR 601.2c, 115.1d).
    AnyNumberRunHeldToEight,
    /// An "any number of target" run word offers no `DONE`: the caster must take every
    /// candidate (CR 601.2c, 115.1d).
    OpenRunOffersNoDone,
    /// An "up to X target" run word's X is offered only as far as the run holds, though
    /// the caster may announce more and choose fewer targets (CR 601.2c).
    OpenXHeldToRunRoom,
    /// An "any number of target" or "up to X target" run word ends when its first 32
    /// entries are full, though a legal target is left (CR 601.2c, 115.1d).
    OpenRunNeverGrows,
    /// A run word that grows past 32 entries loses the targets chosen before (CR 601.2c).
    GrownRunForgetsItsTargets,
    /// Of the targets an amount is divided over, those past the first 32 entries of the run
    /// take no share (CR 601.2d).
    SharesEndAtThirtyTwo,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AnyNumberRunHeldToEight, "any-number-run-held-to-eight"),
    (M::OpenRunOffersNoDone, "open-run-offers-no-done"),
    (M::OpenXHeldToRunRoom, "open-x-held-to-run-room"),
    (M::OpenRunNeverGrows, "open-run-never-grows"),
    (
        M::GrownRunForgetsItsTargets,
        "grown-run-forgets-its-targets",
    ),
    (M::SharesEndAtThirtyTwo, "shares-end-at-thirty-two"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AnyNumberRunHeldToEight,
        &["601.2c"],
        &[
            "a-real-any-number-spell-destroys-nine-chosen-creatures",
            "a-real-read-count-ability-destroys-nine-chosen-creatures",
            "a-real-trigger-puts-counters-on-nine-chosen-creatures",
            "a-real-per-target-spell-doubles-counters-on-nine-creatures-and-pays-for-eight",
        ],
    ),
    (
        M::OpenRunOffersNoDone,
        &["601.2c"],
        &[
            "a-real-any-number-run-word-ends-with-done",
            "a-real-any-number-spell-destroys-nine-chosen-creatures",
            "a-real-read-count-ability-word-ends-with-done",
            "a-real-trigger-puts-counters-on-nine-chosen-creatures",
        ],
    ),
    (
        M::OpenXHeldToRunRoom,
        &["601.2c"],
        &["a-real-up-to-x-target-word-takes-an-x-past-the-runs-room"],
    ),
    (
        M::OpenRunNeverGrows,
        &["601.2c"],
        &[
            "a-real-up-to-x-target-word-destroys-thirty-three-chosen-artifacts",
            "a-watcher-triggers-for-each-of-thirty-four-creatures-that-become-targets-of-one-spell",
            "a-real-read-count-ability-destroys-thirty-three-chosen-creatures",
        ],
    ),
    (
        M::GrownRunForgetsItsTargets,
        &["601.2c"],
        &[
            "a-real-up-to-x-target-word-destroys-thirty-three-chosen-artifacts",
            "a-real-read-count-ability-destroys-thirty-three-chosen-creatures",
        ],
    ),
    (
        M::SharesEndAtThirtyTwo,
        &["601.2d"],
        &["a-real-divided-damage-gives-each-of-forty-targets-its-share"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AnyNumberRunHeldToEight, "gx-core::control::cast::run"),
    (M::OpenRunOffersNoDone, "gx-core::control::cast::run"),
    (M::OpenXHeldToRunRoom, "gx-core::control::cast::count"),
    (M::OpenRunNeverGrows, "gx-core::control::cast::run"),
    (
        M::GrownRunForgetsItsTargets,
        "gx-state::event::emit::cast",
    ),
    (M::SharesEndAtThirtyTwo, "gx-core::control::cast::divide"),
];
