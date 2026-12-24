// group: XJudged + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::x_judged`: the engine points for the X at which a mode and an alternative cost
//! that holds X are judged (`gx-core::control::cast`; CR 107.3a, 202.3e, 601.2b). Each is a cold wrong branch behind
//! `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"), compiled in a debug build only.

group! {
    XJudged;
    /// The X of an alternative cost is not counted in the spell's mana value when the spell is listed
    /// (wrong, CR 107.3a, 202.3e).
    AltCostXChangesNoTarget,
    /// A mode is offered by the targets it has at X = 0 (wrong, CR 601.2b, 202.3e).
    ModeJudgedAtXZero,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AltCostXChangesNoTarget, "alt-cost-x-changes-no-target"),
    (M::ModeJudgedAtXZero, "mode-judged-at-x-zero"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AltCostXChangesNoTarget,
        &["702.16b"],
        &[
            "a-spell-is-castable-when-the-x-of-its-alternative-cost-finds-a-target",
            "a-spell-is-not-castable-when-no-x-of-its-alternative-cost-finds-a-target",
        ],
    ),
    (
        M::ModeJudgedAtXZero,
        &["702.16b"],
        &[
            "a-mode-is-offered-when-a-higher-x-finds-its-target",
            "modes-that-find-their-targets-only-at-different-x-are-not-chosen-together",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AltCostXChangesNoTarget, "gx-core::control::cast::candidates"),
    (M::ModeJudgedAtXZero, "gx-core::control::cast::modes"),
];
