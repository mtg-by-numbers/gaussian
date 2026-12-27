// group: EngTargetChooser + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_target_chooser`: the engine points for who chooses
//! the targets of a triggered ability (CR 603.3d, 601.2c) and for targets chosen from one
//! player's cards once the first has left (CR 608.2b). A variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngTargetChooser;
    /// The controller of the ability chooses its targets, whoever the text names (CR 603.3d).
    TargetChooserIsController,
    /// A card that left its graveyard was nobody's, so no other target shares its owner
    /// (CR 108.4a, 601.2c, 608.2b).
    GoneTargetSharesNoPlayer,
    /// A new first target is offered from a graveyard with no card for a later place (CR 115.7d).
    NewFirstStrandsLater,
    /// A later place may keep its card though the new first target is of another graveyard
    /// (CR 115.7d).
    KeptOfAnotherGraveyard,
}

const COPY: &str = "a-real-copys-new-first-graveyard-card-needs-one-for-every-later-place";
const CHANGED: &str = "a-real-spells-new-targets-all-come-from-the-new-first-ones-graveyard";

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::TargetChooserIsController,
        "target-chooser-is-controller",
    ),
    (M::GoneTargetSharesNoPlayer, "gone-target-shares-no-player"),
    (M::NewFirstStrandsLater, "new-first-target-strands-later"),
    (
        M::KeptOfAnotherGraveyard,
        "kept-target-of-another-graveyard",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TargetChooserIsController,
        &["603.3d"],
        &["a-real-upkeep-trigger-lets-that-player-choose-the-target-and-judges-it-for-its-controller"],
    ),
    (
        M::GoneTargetSharesNoPlayer,
        &["601.2c"],
        &["three-real-targets-from-one-graveyard-are-chosen-only-where-three-stand"],
    ),
    (M::NewFirstStrandsLater, &["115.7d"], &[COPY, CHANGED]),
    (M::KeptOfAnotherGraveyard, &["115.7d"], &[COPY, CHANGED]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::TargetChooserIsController,
        "gx-core::control::trigger::targets",
    ),
    (
        M::GoneTargetSharesNoPlayer,
        "gx-core::filter_cx::targets",
    ),
    (M::NewFirstStrandsLater, "gx-core::control::cast::shared"),
    (M::KeptOfAnotherGraveyard, "gx-core::control::cast::shared"),
];
