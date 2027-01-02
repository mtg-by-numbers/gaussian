// group: KeptPlayer + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::kept_player`: the engine point for a player a permanent keeps
//! (`gx-core::chosen::value`; CR 607.2d, 614.12). A one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"); and the wrong compile
//! of a player chosen as an instruction is followed (CR 608.2d), behind `toggle::on("name")` in
//! `gx-compile::routine::pick_player`. Compiled in a debug build only.

group! {
    KeptPlayer;
    /// "The chosen player" is the controller of the permanent that chose (wrong, CR 607.2d).
    ChosenPlayerIsController,
    /// The player picked in a resolution is the controller, whoever was picked (wrong, CR 608.2d).
    PickedPlayerIsYou,
    /// The player who gains control of a permanent is chosen though that is gone or a new object (wrong, CR 608.2d, 400.7).
    NewControllerOfNothingIsChosen,
}

/// The `toggle` name of the wrong compile, for `Mutation::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ChosenPlayerIsController => None,
        M::PickedPlayerIsYou => Some("picked-player-is-you"),
        M::NewControllerOfNothingIsChosen => Some("new-controller-of-nothing-is-chosen"),
    }
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ChosenPlayerIsController, "chosen-player-is-controller")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ChosenPlayerIsController,
        &["607.2d", "607.5a", "800.4"],
        &[
            "a-cast-by-the-chosen-player-triggers-and-no-other-cast",
            "a-chosen-player-who-left-has-nothing-to-count-and-hears-nothing",
            "a-chosen-player-who-left-is-nobody",
            "a-copy-has-no-chosen-player-to-name",
            "a-real-chosen-creature-and-chosen-seat-follow-the-source",
            "a-real-chosen-seat-concedes-in-four-player-and-controller-wins",
            "a-static-shrinks-its-source-by-the-chosen-players-hand",
            "a-token-copy-chooses-its-own-player-and-a-later-copy-has-none",
            "combat-damage-to-one-player-is-dealt-to-the-chosen-player-too",
            "damage-to-the-chosen-player-and-their-permanents-is-doubled",
            "damage-to-the-source-is-dealt-to-the-chosen-player-after-it-left",
            "sizes-count-what-the-chosen-player-has-as-it-changes",
            "the-chosen-player-gains-control-and-stays-the-chosen-player",
            "the-player-chosen-as-it-enters-is-the-one-its-ability-names",
            "upkeep-triggers-of-the-chosen-player-only",
        ],
    ),
    (
        M::PickedPlayerIsYou,
        &["102.3", "110.2a", "509.1b", "613.1b"],
        &[
            "a-real-gate-enters-paying-life-and-bars-most-life-players-blockers",
            "a-real-attacker-is-given-away-at-end-of-combat-when-the-flip-is-lost",
            "a-real-handoff-draws-the-value-and-gives-the-permanent-away",
            "a-real-horse-goes-to-an-opponent-whose-upkeep-arms-the-others",
            "a-real-land-tapped-for-mana-goes-to-an-opponent-at-the-end-step",
            "a-real-wish-finds-a-card-and-goes-to-the-opponent-its-controller-picks",
            "a-real-chosen-opponents-hand-says-how-many-cards-are-drawn",
            "a-real-chosen-opponent-takes-a-card-back-from-their-own-graveyard",
            "a-real-opponent-of-the-controllers-choice-picks-the-card",
            "a-real-opponent-of-the-controllers-choice-gains-the-target",
            "a-real-source-returns-under-the-control-of-the-chosen-opponent",
            "a-real-source-that-comes-back-is-the-chosen-opponents-to-choose-for",
            "a-real-source-goes-to-the-opponent-chosen-once-the-coin-is-lost",
            "a-real-evoked-creature-counts-the-chosen-opponents-hand-as-it-leaves",
            "a-real-opponent-of-the-controllers-choice-bins-one-of-the-revealed-cards",
            "a-real-opponent-of-the-controllers-choice-picks-the-creature-that-enters",
        ],
    ),
    (
        M::NewControllerOfNothingIsChosen,
        &["608.2d", "400.7"],
        &[
            "a-real-creature-back-in-hand-asks-for-no-new-controller",
            "a-real-source-that-left-returns-under-nobody-and-asks-for-no-opponent",
            "a-real-token-that-exiles-itself-cannot-return-and-asks-for-no-opponent",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ChosenPlayerIsController, "gx-core::chosen::value"),
    (M::PickedPlayerIsYou, "gx-compile::routine::pick_player"),
    (
        M::NewControllerOfNothingIsChosen,
        "gx-compile::routine::pick_player",
    ),
];
