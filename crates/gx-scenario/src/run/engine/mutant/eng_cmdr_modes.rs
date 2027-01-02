// group: EngCmdrModes + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_cmdr_modes`: the engine point of a
//! spell or trigger whose count of modes a condition decides, such as a commander
//! under its controller's control (CR 700.2, 603.3c, 903.3; docs/hld/16-scenarios.md, "Engine points").

group! {
    EngCmdrModes;
    /// The condition always holds, so every caster may choose both modes, with or
    /// without a commander under their control (wrong, CR 700.2, 903.3).
    CommanderModesIgnoreCommander,
    /// A spell that chooses any number of modes once kicked is not listed when none can be chosen
    /// (wrong, CR 107.1c, 601.2b).
    KickedWithoutAModeUnlisted,
    /// A spell whose only target is one that its kicker gives it is listed from a hand alone, not cast for nothing,
    /// from a graveyard or as something resolves (wrong, CR 118.9d, 702.33d).
    KickedTargetFromAHandOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CommanderModesIgnoreCommander, "commander-modes-ignore-commander"),
    (M::KickedWithoutAModeUnlisted, "kicked-without-a-mode-unlisted"),
    (M::KickedTargetFromAHandOnly, "kicked-for-a-target-from-a-hand-only"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::KickedWithoutAModeUnlisted,
    &["107.1c"],
    &[
        "a-real-kicked-commander-is-castable-from-the-command-zone-with-no-mode",
        "a-real-kicked-instant-is-castable-for-free-with-no-mode-if-its-kicker-is-paid",
        "a-real-kicked-instant-is-castable-from-a-graveyard-with-no-mode",
        "a-real-kicked-instant-is-castable-from-exile-with-no-mode",
        "a-real-kicked-instant-that-cascade-exiles-is-castable-with-no-mode",
        "a-real-kicked-instant-is-castable-with-no-mode-while-every-player-has-shroud",
        "a-real-kicked-sorcery-is-castable-with-no-mode-and-its-kicker-can-not-be-declined",
    ],
), (
    M::KickedTargetFromAHandOnly,
    &["702.33d"],
    &[
        "a-real-kicked-spell-is-cast-as-an-ability-resolves-for-the-target-that-its-kicker-gives-it",
        "a-real-spell-cast-without-paying-its-mana-cost-is-kicked-for-the-target-that-its-kicker-gives-it",
        "a-real-spell-with-a-given-flashback-is-kicked-for-the-target-that-its-kicker-gives-it",
    ],
), (
    M::CommanderModesIgnoreCommander,
    &["700.2a", "603.3c"],
    &[
        "a-commander-another-player-controls-does-not-offer-a-second-mode",
        "a-real-kicked-instant-follows-all-three-of-its-modes-in-order",
        "a-real-spell-whose-condition-fails-as-it-is-cast-chooses-one-mode",
        "a-real-trigger-whose-condition-fails-chooses-one-mode",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CommanderModesIgnoreCommander, "gx-core::control::cast::modes"),
    (M::KickedWithoutAModeUnlisted, "gx-core::control::cast::kick"),
    (M::KickedTargetFromAHandOnly, "gx-core::control::cast::origin"),
];
