// group: EngChosenColour + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_chosen_colour`: engine points for a
//! static ability's layer-5 chosen colour read from its source's entry mark
//! (CR 105.3, 607.2d, 613.1e). A variant is a one-line wrong branch in
//! `gx-view::chars::chosen` behind `gx_state::mutant::on("name")`; debug
//! builds only.

group! {
    EngChosenColour;
    /// A static's chosen-colour layer-5 part does nothing, leaving affected
    /// permanents at their printed colours (wrong, CR 613.1e).
    ChosenColourStaticIgnored,
    /// A static's chosen-colour layer-5 part reads white instead of the
    /// source's chosen-colour mark (wrong, CR 607.2d, 613.1e).
    ChosenColourReadsWhite,
    /// A static's chosen-colour set adds the chosen colour instead of
    /// replacing previous colours (wrong, CR 105.3, 613.1e).
    SetChosenColourAdds,
}

const SELF_ONLY: &str = "a-real-permanent-entering-with-a-chosen-colour-is-that-colour";
const NONLANDS: &str = "a-real-static-makes-nonland-permanents-the-chosen-colour-only";

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ChosenColourStaticIgnored, "static-chosen-colour-ignored"),
    (
        M::ChosenColourReadsWhite,
        "static-chosen-colour-always-white",
    ),
    (M::SetChosenColourAdds, "static-chosen-colour-adds"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ChosenColourStaticIgnored,
        &["613.1e"],
        &[SELF_ONLY, NONLANDS],
    ),
    (
        M::ChosenColourReadsWhite,
        &["613.1e"],
        &[SELF_ONLY, NONLANDS],
    ),
    (M::SetChosenColourAdds, &["613.1e"], &[NONLANDS]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ChosenColourStaticIgnored, "gx-view::chars::chosen"),
    (M::ChosenColourReadsWhite, "gx-view::chars::chosen"),
    (M::SetChosenColourAdds, "gx-view::chars::chosen"),
];
