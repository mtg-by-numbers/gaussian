//! `gx-scenario::run::engine::mutant::repl_r5`: engine points for "can't"
//! effects, a static prevention of a fixed amount and a replacement on a
//! contained event (CR 614.17b, 614.17d, 615.10, 616.1g). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    ReplR5;
    /// A cost whose life payment is a loss that can't happen is still
    /// payable: the ability is offered (CR 614.17b).
    CantLoseCostPayable,
    /// A "can't" effect is not read for a permanent entering the
    /// battlefield: a creature card enters under "permanents can't enter"
    /// (CR 614.17d).
    CantEnterIgnored,
    /// A static prevention of a fixed amount prevents the whole damage
    /// event (CR 615.10).
    PreventAmountWhole,
    /// A replacement of the life loss contained in damage to a player is
    /// offered with the damage's own replacements, before the damage effect
    /// has been chosen (CR 616.1g).
    ContainedLossOffered,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CantLoseCostPayable, "cant-lose-cost-payable"),
    (M::CantEnterIgnored, "cant-enter-ignored"),
    (M::PreventAmountWhole, "prevent-amount-whole"),
    (M::ContainedLossOffered, "contained-loss-offered"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CantLoseCostPayable,
        &["614.17b"],
        &["a-cost-that-includes-an-event-that-cant-happen-cannot-be-paid"],
    ),
    (
        M::CantEnterIgnored,
        &["614.17d"],
        &["a-cant-enter-effect-from-another-permanent-stops-the-entry"],
    ),
    (
        M::PreventAmountWhole,
        &["615.10"],
        &["a-static-prevention-of-one-applies-to-each-damage-event"],
    ),
    (
        M::ContainedLossOffered,
        &["616.1g"],
        &["a-loss-replacement-waits-for-the-damage-replacement"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CantLoseCostPayable, "gx-core::control::pay"),
    (M::CantEnterIgnored, "gx-core::replace::qual"),
    (M::PreventAmountWhole, "gx-core::replace"),
    (M::ContainedLossOffered, "gx-core::replace"),
];
