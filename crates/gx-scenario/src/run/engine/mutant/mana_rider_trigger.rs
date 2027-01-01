// group: ManaRiderTrigger + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::mana_rider_trigger`: the engine points of
//! mana that makes a trigger when it is spent (CR 106.6, 603.7a): a one-line
//! wrong branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md,
//! "Engine points").

group! {
    ManaRiderTrigger;
    /// A rider's trigger is made for a spell of any kind (wrong, CR 106.6, 603.7a).
    RiderAnySpellTriggers,
    /// A rider that reads the seat's commanders reads only one on the battlefield (wrong, CR 903.3).
    RiderCommanderOnBattlefieldOnly,
    /// A rider that reads the seat's commanders reads only the first (wrong, CR 903.3).
    RiderFirstCommanderOnly,
    /// A mana ability limited to the commander's identity makes any colour (wrong, CR 903.4f).
    IdentityManaLimitIgnored,
    /// Mana that gives a counter gives one however many units are spent (wrong, CR 106.6, 614.1c).
    ManaCounterOnce,
    /// Mana that counts the casts of a commander leaves the one it pays for out (wrong, CR 903.8, 601.2i).
    ManaCountsEarlierCastsOnly,
    /// One trigger is made however many units are spent (wrong, CR 603.7a).
    ManaTriggerOnce,
    /// Mana for some spells alone that makes them uncounterable does not (wrong, CR 101.2, 106.6).
    LimitedManaGivesNothing,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RiderAnySpellTriggers, "mana-rider-any-spell-triggers"),
    (M::RiderCommanderOnBattlefieldOnly, "mana-rider-reads-battlefield-commander-only"),
    (M::RiderFirstCommanderOnly, "mana-rider-reads-first-commander-only"),
    (M::IdentityManaLimitIgnored, "mana-identity-limit-ignored"),
    (M::ManaCounterOnce, "mana-counter-once"),
    (M::ManaCountsEarlierCastsOnly, "mana-counts-earlier-casts-only"),
    (M::ManaTriggerOnce, "mana-trigger-once"),
    (M::LimitedManaGivesNothing, "mana-row-gives-nothing"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RiderAnySpellTriggers,
        &["106.6"],
        &[
            "mana-spent-on-a-spell-that-shares-nothing-makes-no-trigger",
            "mana-spent-on-a-spell-sharing-no-type-with-your-commander-makes-no-trigger",
            "a-real-land-does-not-hear-its-mana-spent-on-a-face-down-spell-with-no-type",
            "mana-spent-on-a-spell-below-the-mana-value-makes-no-trigger",
            "a-real-goggles-mana-copies-no-red-creature-spell",
        ],
    ),
    (
        M::RiderCommanderOnBattlefieldOnly,
        &["106.6"],
        &["mana-spent-on-a-spell-sharing-a-type-with-your-commander-makes-a-trigger"],
    ),
    (
        M::RiderFirstCommanderOnly,
        &["106.6"],
        &["mana-spent-on-a-spell-sharing-a-type-with-the-second-commander-makes-a-trigger"],
    ),
    (
        M::IdentityManaLimitIgnored,
        &["106.6"],
        &["a-real-land-adds-only-a-colour-of-its-commanders-identity"],
    ),
    (
        M::ManaCounterOnce,
        &["106.6"],
        &["each-unit-of-a-real-specialists-mana-puts-a-counter-on-the-creature"],
    ),
    (
        M::ManaCountsEarlierCastsOnly,
        &["106.6"],
        &["a-real-palaces-mana-counts-the-casts-of-the-commander"],
    ),
    (
        M::ManaTriggerOnce,
        &["106.6"],
        &["each-unit-of-the-mana-that-copies-makes-a-copy"],
    ),
    (
        M::LimitedManaGivesNothing,
        &["106.6"],
        &[
            "a-real-sprouts-mana-makes-a-legendary-spell-uncounterable",
            "mana-of-a-chosen-type-makes-its-creature-spell-uncounterable",
        ],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::RiderAnySpellTriggers, "gx-core::mana::rider"),
    (M::RiderCommanderOnBattlefieldOnly, "gx-core::mana::rider"),
    (M::RiderFirstCommanderOnly, "gx-core::mana::rider"),
    (M::IdentityManaLimitIgnored, "gx-core::control::activate::identity"),
    (M::ManaCounterOnce, "gx-core::mana::rider"),
    (M::ManaCountsEarlierCastsOnly, "gx-core::mana::rider"),
    (M::ManaTriggerOnce, "gx-core::mana::rider"),
    (M::LimitedManaGivesNothing, "gx-core::mana::rider"),
];
