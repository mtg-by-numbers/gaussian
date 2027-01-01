//! `gx-scenario::run::engine::mutant::eng_title_c`: engine points that close
//! the last open subrules of partial titles (CR 800.4f and neighbours). A
//! variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a
//! `HOMES` row and the `on(..)` call site.

group! {
    EngTitleC;
    /// A departed seat's question whether to pay a cost passes on to another
    /// player like any other choice, instead of staying unpaid, and so do how much
    /// to pay and which card to cast (CR 800.4f, 800.4g).
    DepartedPayerChoicePassesOn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::DepartedPayerChoicePassesOn, "departed-payer-choice-passes-on")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DepartedPayerChoicePassesOn,
        &["800.4f"],
        &[
            "a-ward-payment-owed-by-a-departed-seat-is-not-paid",
            "how-much-energy-a-departed-player-pays-is-asked-of-nobody",
        ],
    ),
    (
        M::DepartedPayerChoicePassesOn,
        &["800.4"],
        &["a-card-is-cast-by-nobody-once-the-spells-controller-left"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::DepartedPayerChoicePassesOn,
    "gx-core::control::choose::player",
)];
