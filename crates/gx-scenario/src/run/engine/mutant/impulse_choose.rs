// group: ImpulseChoose + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::impulse_choose`: the wrong engine of an
//! impulse exile that lets its player play one chosen card of those exiled
//! (CR 608.2d, 406.1). An engine point is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    ImpulseChoose;
    /// Every exiled card may be played, not the one chosen (wrong, CR 608.2d).
    ImpulseChooseMarksAll,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ImpulseChooseMarksAll, "impulse-choose-marks-all")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ImpulseChooseMarksAll,
    &["406.1"],
    &["a-real-exile-two-then-choose-one-lets-only-that-card-be-played"],
)];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::ImpulseChooseMarksAll, "gx-core::exec::m1p_impulse")];
