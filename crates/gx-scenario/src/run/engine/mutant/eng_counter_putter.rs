//! `gx-scenario::run::engine::mutant::eng_counter_putter`: the engine point for
//! the player who puts counters (CR 122.6, 122.6a). A variant is a one-line
//! wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngCounterPutter;
    /// The `ADD_COUNTERS` row names no putting seat, so "you put counters"
    /// hears whoever holds the turn (CR 122.6a broken).
    OpNamesNoPutter,
    /// A replacement of "you put counters" reads the controller of the
    /// permanent that gets them (CR 122.6a broken).
    PutterIsRecipientController,
    /// The `REMOVE_COUNTERS` and `MOVE_COUNTERS` removal rows name no
    /// removing seat, so "you remove counters" hears whoever holds the turn
    /// (CR 122.6 broken).
    RemoveOpNamesNoRemover,
    /// A cost's counter row names no payer (CR 602.2b, 122.6 broken).
    CostNamesNoPayer,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OpNamesNoPutter, "add-counters-op-names-no-putter"),
    (M::PutterIsRecipientController, "counter-putter-is-recipient-controller"),
    (M::RemoveOpNamesNoRemover, "remove-counters-op-names-no-remover"),
    (M::CostNamesNoPayer, "counter-cost-names-no-payer"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OpNamesNoPutter,
        &["122.6a", "122.6"],
        &["an-add-counters-op-names-the-player-who-puts-them"],
    ),
    (
        M::PutterIsRecipientController,
        &["122.6a", "122.6"],
        &["a-replacement-keyed-on-you-put-counters-reads-the-putting-player"],
    ),
    (
        M::RemoveOpNamesNoRemover,
        &["122.6"],
        &["a-trigger-on-you-remove-counters-hears-the-remover"],
    ),
    (
        M::CostNamesNoPayer,
        &["122.6", "602.2b"],
        &["a-trigger-on-you-remove-counters-hears-the-remover"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OpNamesNoPutter, "gx-core::exec::seat_ops"),
    (M::PutterIsRecipientController, "gx-core::replace::filters"),
    (M::RemoveOpNamesNoRemover, "gx-core::exec::seat_ops"),
    (M::CostNamesNoPayer, "gx-core::control::activate::costs::counters"),
];
