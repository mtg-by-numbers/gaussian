// group: Cr103MulliganOrder + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_103_mulligan_order`: the engine
//! point of the order a seat gives the cards it puts on the bottom after its
//! mulligans (CR 103.5; `gx_core::control::game::order`, #6262). A variant is
//! a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build
//! only.

group! {
    Cr103MulliganOrder;
    /// Two or more bottomed cards stay in the order of the pick list, and
    /// the seat is never asked their order (wrong, CR 103.5).
    MulliganBottomsUnordered,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::MulliganBottomsUnordered, "mulligan-bottoms-unordered")];

/// No engine point is rule-wide: one card bottomed asks no order, so the
/// citers of 103.5 that bottom one card are right on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::MulliganBottomsUnordered,
    &["103.5"],
    &[
        "spot-mulligan-two-bottoms-are-ordered",
        "spot-mulligan-free-first-then-three-bottoms-are-ordered",
        "spot-mulligan-three-bottoms-in-a-duel-are-ordered",
    ],
)];

/// The module each engine point breaks (the 103.5 row's home).
pub const HOMES: &[(M, &str)] = &[(M::MulliganBottomsUnordered, "gx-core::control::game")];
