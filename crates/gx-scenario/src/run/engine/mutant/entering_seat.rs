// group: EnteringSeat + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::entering_seat`: the engine point for the seat an entering permanent is read under
//! (`gx-core::act::entering`; CR 614.12, 110.2a). The variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EnteringSeat;
    /// A card an effect puts onto the battlefield is read as its owner's (wrong, CR 614.12, 110.2a: it is
    /// read under the player it enters under).
    EnteringReadUnderOwner,
}

/// The `gx_state::mutant::on` name the variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::EnteringReadUnderOwner, "entering-read-under-owner")];

/// The engine point is not rule-wide: it is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// The claim-scoped engine point: CR ids and the scenario file stems it must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EnteringReadUnderOwner,
    &["614.12", "110.2a"],
    &[
        "a-creature-put-down-from-an-opponents-graveyard-enters-tapped-as-one-of-its-new-controllers",
        "a-land-put-down-from-an-opponents-graveyard-enters-untapped-for-its-new-controller",
        "a-land-put-down-from-a-graveyard-is-not-its-owners-for-their-enters-untapped",
"a-land-played-from-the-exiled-cards-of-another-player-enters-tapped-under-its-new-controller",
"a-played-land-is-not-its-owners-for-their-enters-untapped",
    ],
)];

/// The module the engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::EnteringReadUnderOwner, "gx-core::replace")];
