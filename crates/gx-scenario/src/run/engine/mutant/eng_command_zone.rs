// group: EngCommandZone + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_command_zone`: engine points for a
//! triggered ability that works in the command zone or on the battlefield
//! (CR 113.6b, 113.8, 903.6, 601.2f). A variant is a one-line wrong branch behind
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
    /// A permanent lists a command-zone-or-battlefield trigger twice, so one
    /// attack triggers it twice (CR 903.6).
    TriggerListedTwice,
    /// "Whenever you attack" counts another seat's attack as its
    /// controller's (CR 508.3d, 113.8).
    AnotherSeatsAttackCounts,
    /// A trigger that works in the command zone alone is listed from the
    /// battlefield too (CR 113.6b, 903.6).
    CommandAloneTriggerOnBattlefield,
    /// An activated ability of the command zone alone is offered from the
    /// battlefield too (CR 113.6b, 903.6).
    CommandAbilityOnBattlefield,
    /// A card in the command zone lowers no cost, so a reduction that works
    /// there changes nothing (CR 113.6b, 903.6, 601.2f).
    CommandCostModUnlisted,
    /// An "other" spell reduction lowers its own source card too (CR 601.2f).
    OtherSpellIncludesItsOwnSource,
    /// An emblem's activated ability is offered to its owner's opponents and not to its owner
    /// (CR 114.2, 114.4, 602.2).
    EmblemAbilityForOpponents,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CommandCardListsNothing, "command-zone-trigger-unlisted"),
    (M::TriggerListedFromYards, "command-zone-trigger-listed-everywhere"),
    (
        M::StolenTriggerForOwner,
        "command-zone-trigger-for-the-owner-of-a-stolen-one",
    ),
    (M::TriggerListedTwice, "command-zone-trigger-listed-twice"),
    (M::AnotherSeatsAttackCounts, "trigger-you-is-any-seat"),
    (
        M::CommandAloneTriggerOnBattlefield,
        "command-alone-trigger-on-battlefield",
    ),
    (M::CommandAbilityOnBattlefield, "command-ability-on-battlefield"),
    (M::CommandCostModUnlisted, "command-zone-cost-mod-unlisted"),
    (
        M::OtherSpellIncludesItsOwnSource,
        "other-spell-includes-its-own-source",
    ),
    (M::EmblemAbilityForOpponents, "emblem-ability-for-opponents"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EmblemAbilityForOpponents,
        &["109.4c"],
        &["a-real-emblem-s-activated-ability-is-its-owner-s-from-the-command-zone"],
    ),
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
        &[
            "a-stolen-commander-triggers-for-the-thief-and-not-its-owner",
            "a-commander-taken-and-returned-triggers-for-each-controller",
        ],
    ),
    (
        M::TriggerListedTwice,
        &["113.6b"],
        &["a-cast-commander-triggers-once-for-its-owner"],
    ),
    (
        M::AnotherSeatsAttackCounts,
        &["113.8"],
        &["a-cast-commander-does-not-trigger-for-another-seat"],
    ),
    (
        M::CommandAloneTriggerOnBattlefield,
        &["113.6b"],
        &["a-real-command-zone-only-trigger-works-in-the-command-zone-and-not-on-the-battlefield"],
    ),
    (
        M::CommandAbilityOnBattlefield,
        &["113.6b"],
        &["a-real-command-zone-ability-puts-its-commander-onto-the-battlefield"],
    ),
    (
        M::CommandCostModUnlisted,
        &["113.6b"],
        &["a-real-command-zone-cost-reduction-lowers-other-spells-and-not-its-own-card"],
    ),
    (
        M::OtherSpellIncludesItsOwnSource,
        &["601.2f"],
        &["a-real-command-zone-cost-reduction-lowers-other-spells-and-not-its-own-card"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EmblemAbilityForOpponents, "gx-core::control::activate::hand"),
    (M::CommandCardListsNothing, "gx-view::trig_index::rebuild"),
    (M::TriggerListedFromYards, "gx-view::trig_index::rebuild"),
    (M::StolenTriggerForOwner, "gx-core::trigger::observe"),
    (M::TriggerListedTwice, "gx-view::trig_index::rebuild"),
    (M::AnotherSeatsAttackCounts, "gx-core::trigger::program"),
    (M::CommandAloneTriggerOnBattlefield, "gx-view::trig_index::rebuild"),
    (M::CommandAbilityOnBattlefield, "gx-core::control::activate::hand"),
    (M::CommandCostModUnlisted, "gx-core::control::cast::costmods"),
    (M::OtherSpellIncludesItsOwnSource, "gx-core::control::cast::costmods"),
];
