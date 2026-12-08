//! `gx-scenario::run::engine::mutant::lo7_parts`: engine points for the parts
//! of a card (CR 202.2f). A variant is a one-line wrong branch in `gx-view`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    Lo7Parts;
    /// A layer-5 effect that sets colours adds them to the object's colours
    /// instead of replacing them (wrong, CR 202.2f, 105.3).
    ColourSetKeepsOld,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ColourSetKeepsOld, "colour-set-keeps-old")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ColourSetKeepsOld,
        &["202.2f"],
        &[
            "a-new-colour-replaces-the-old",
            "a-real-spell-sets-the-colour-of-a-spell-or-permanent",
        ],
    ),
    (
        M::ColourSetKeepsOld,
        &["613.1e"],
        &[
            "a-real-spell-sets-the-colour-of-a-spell-or-permanent",
            "a-copy-of-an-either-zone-spell-may-switch-target-kind",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ColourSetKeepsOld, "gx-view::chars")];
