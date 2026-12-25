// group: EngNextTime + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_next_time`: engine points for what follows
//! the next damage of one source (CR 614.9, 615.5). Each variant is a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`, compiled in a debug
//! build only.

group! {
    EngNextTime;
    /// The damage stays with the player or object it was for (wrong, CR 614.9).
    RedirectBackToRecipient,
    /// One card is exiled, whatever was prevented (wrong, CR 615.5).
    PreventedExilesOne,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RedirectBackToRecipient, "redirect-back-to-recipient"),
    (M::PreventedExilesOne, "prevented-exiles-one"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RedirectBackToRecipient,
        &["614.9"],
        &[
            "a-real-spell-turns-a-spells-damage-on-its-controller",
            "a-real-spell-turns-damage-to-a-creature-on-its-sources-controller",
        ],
    ),
    (
        M::PreventedExilesOne,
        &["615.5"],
        &["a-real-artifact-exiles-as-many-cards-as-damage-prevented"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RedirectBackToRecipient, "gx-core::replace::damage_to"),
    (M::PreventedExilesOne, "gx-core::replace::rider"),
];
