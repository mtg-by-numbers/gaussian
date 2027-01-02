//! `gx-scenario::run::engine::mutant::eng_counter_putter`: the engine point for
//! the player who puts or removes counters (CR 122.6, 122.6a, 603.2c). A variant is a one-line
//! wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngCounterPutter;
    /// The `ADD_COUNTERS` row names no putting seat, so "you put counters"
    /// hears whoever holds the turn (CR 122.6a broken).
    OpNamesNoPutter,
    /// A replacement of "you put counters" reads the controller of the
    /// permanent that gets them (CR 122.6a broken).
    PutterIsRecipientController,
    /// The `REMOVE_COUNTERS` and `MOVE_COUNTERS` removal rows name no
    /// removing seat, so "you remove counters" hears whoever holds the turn
    /// (CR 122.6 broken).
    RemoveOpNamesNoRemover,
    /// A cost's counter row names no payer (CR 602.2b, 122.6 broken).
    CostNamesNoPayer,
    /// A removal no player made (damage, a state-based action) is heard as
    /// the active player's (CR 122.6, 120.3c broken).
    NoRemoverIsActiveSeat,
    /// A compiled "you remove counters" row reads the controller of the
    /// object that held them, not the remover (CR 122.6 broken).
    RemoverIsHolder,
    /// A removal of several counters is one occurrence for a row that hears
    /// each counter (CR 603.2c broken).
    RemovalOneOccurrence,
    /// The -1/-1 counters of wither or infect damage name no player, so the
    /// controller of the damaged creature is heard as the one who puts them
    /// (CR 120.3d broken).
    DamageCountersNameNoPutter,
    /// Several counters put at once are one occurrence for a row that hears
    /// each counter (CR 603.2c, 122.6 broken).
    PutOneOccurrence,
    /// The row of an effect about "you put counters" hears every player (CR 109.5, 122.6 broken).
    MadeRowHearsEveryPutter,
    /// `ADD_COUNTERS` ignores an explicit putting seat and credits the ability's controller (CR 122.6 broken).
    PutterIsAbilityController,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OpNamesNoPutter, "add-counters-op-names-no-putter"),
    (
        M::PutterIsRecipientController,
        "counter-putter-is-recipient-controller",
    ),
    (
        M::RemoveOpNamesNoRemover,
        "remove-counters-op-names-no-remover",
    ),
    (M::CostNamesNoPayer, "counter-cost-names-no-payer"),
    (
        M::NoRemoverIsActiveSeat,
        "removal-by-no-player-is-the-active-seat",
    ),
    (M::RemoverIsHolder, "removal-by-the-holder"),
    (M::RemovalOneOccurrence, "removed-counters-one-occurrence"),
    (
        M::DamageCountersNameNoPutter,
        "damage-counters-name-no-putter",
    ),
    (M::PutOneOccurrence, "put-counters-one-occurrence"),
    (M::MadeRowHearsEveryPutter, "made-row-hears-every-putter"),
    (M::PutterIsAbilityController, "add-counters-putter-is-controller"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MadeRowHearsEveryPutter,
        &["122.6"],
        &["one-more-counter-is-put-by-the-player-who-made-the-effect"],
    ),
    (
        M::PutterIsAbilityController,
        &["122.6"],
        &[
            "a-real-opponent-who-puts-a-counter-by-another-players-ability-is-credited",
            "a-real-opponent-who-amasses-by-another-players-ability-is-credited",
            "a-real-upkeep-player-who-puts-a-flood-counter-is-credited",
            "each-player-puts-their-own-counter-on-the-creature-they-keep",
        ],
    ),
    (
        M::OpNamesNoPutter,
        &["122.6a", "122.6"],
        &["an-add-counters-op-names-the-player-who-puts-them"],
    ),
    (
        M::PutterIsRecipientController,
        &["122.6a", "122.6"],
        &["a-replacement-keyed-on-you-put-counters-reads-the-putting-player"],
    ),
    (
        M::RemoveOpNamesNoRemover,
        &["122.6"],
        &["a-trigger-on-you-remove-counters-hears-the-remover"],
    ),
    (
        M::CostNamesNoPayer,
        &["122.6", "602.2b"],
        &["a-trigger-on-you-remove-counters-hears-the-remover"],
    ),
    (
        M::NoRemoverIsActiveSeat,
        &["122.6", "120.3c"],
        &["a-compiled-you-remove-counters-trigger-hears-only-its-remover"],
    ),
    (
        M::RemoverIsHolder,
        &["122.6"],
        &["a-compiled-you-remove-counters-trigger-hears-only-its-remover"],
    ),
    (
        M::RemovalOneOccurrence,
        &["122.6"],
        &["each-counter-removed-at-once-is-an-occurrence"],
    ),
    (
        M::DamageCountersNameNoPutter,
        &["120.3d", "702.90c"],
        &[
            "counters-from-a-real-infect-source-are-put-by-its-controller",
            "counters-from-a-stolen-infect-source-are-put-by-its-last-controller",
            "counters-from-real-wither-combat-damage-are-put-by-the-attacker",
            "a-real-source-that-left-still-put-the-counters-its-damage-became",
        ],
    ),
    (
        M::PutOneOccurrence,
        &["122.6"],
        &[
            "a-real-trigger-on-a-counter-triggers-for-each-counter-put-at-once",
            "a-real-trigger-on-a-counter-hears-each-counter-a-creature-enters-with",
            "a-real-trigger-hears-each-lore-counter-its-controller-puts-on-a-saga",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OpNamesNoPutter, "gx-core::exec::seat_ops"),
    (M::PutterIsRecipientController, "gx-core::replace::filters"),
    (M::MadeRowHearsEveryPutter, "gx-core::replace::filters"),
    (M::RemoveOpNamesNoRemover, "gx-core::exec::seat_ops"),
    (
        M::CostNamesNoPayer,
        "gx-core::control::activate::costs::counters",
    ),
    (M::NoRemoverIsActiveSeat, "gx-core::trigger::last_removed"),
    (M::RemoverIsHolder, "gx-core::trigger::program"),
    (M::RemovalOneOccurrence, "gx-core::trigger::last_removed"),
    (M::DamageCountersNameNoPutter, "gx-core::act::points"),
    (M::PutOneOccurrence, "gx-core::trigger::last_removed"),
];
