// group: EngCommandZone + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_command_zone`: engine points for a
//! triggered ability that works in the command zone or on the battlefield
//! (CR 113.6b, 113.8, 903.6). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngCommandZone;
    /// A card in the command zone lists no trigger, so a trigger that says it
    /// works there never triggers (CR 113.6b, 903.6).
    CommandCardListsNothing,
    /// A trigger that works in the command zone or on the battlefield is
    /// listed from a graveyard too (CR 113.6b).
    TriggerListedFromYards,
    /// A permanent's trigger is controlled by its owner, so a stolen
    /// commander's trigger is the owner's and not the thief's (CR 113.8,
    /// 603.3a).
    StolenTriggerForOwner,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CommandCardListsNothing, "command-zone-trigger-unlisted"),
    (M::TriggerListedFromYards, "command-zone-trigger-listed-everywhere"),
    (
        M::StolenTriggerForOwner,
        "command-zone-trigger-for-the-owner-of-a-stolen-one",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CommandCardListsNothing,
        &["113.6b"],
        &["a-real-command-zone-trigger-works-from-the-command-zone-and-the-battlefield"],
    ),
    (
        M::TriggerListedFromYards,
        &["113.6b"],
        &["a-real-command-zone-trigger-works-from-the-command-zone-and-the-battlefield"],
    ),
    (
        M::StolenTriggerForOwner,
        &["113.8"],
        &["a-stolen-commander-triggers-for-the-thief-and-not-its-owner"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CommandCardListsNothing, "gx-view::trig_index::rebuild"),
    (M::TriggerListedFromYards, "gx-view::trig_index::rebuild"),
    (M::StolenTriggerForOwner, "gx-core::trigger::observe"),
];
