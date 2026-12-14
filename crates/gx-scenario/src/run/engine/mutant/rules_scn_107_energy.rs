// group: Rules107Energy + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::rules_scn_107_energy`: the wrong engine
//! for paying energy as a cost (CR 107.14, 118.3): a payment the payer cannot
//! make in full is offered anyway, or one counter leaves whatever the cost.

group! {
    Rules107Energy;
    /// An activation costing more energy than the payer holds is offered
    /// (wrong, CR 107.14, 118.3).
    EnergyCostOfferedShort,
    /// An energy cost removes one counter, whatever its amount (wrong,
    /// CR 107.14).
    EnergyCostTakesOne,
    /// Two mana abilities that each cost energy are each judged against the
    /// whole count, not the one count they share (wrong, CR 118.10, 107.14).
    ManaEnergyBudgetIgnored,
    /// An activated ability's own energy is not taken from what its mana
    /// abilities may spend, so the one count is spent twice (wrong,
    /// CR 118.10, 107.14).
    AbilityEnergyNotReserved,
    /// A payment of any amount of energy takes one counter, whatever number
    /// was picked (wrong, CR 107.14, 107.1c).
    EnergyAnyPaysOne,
    /// A "tapped for mana" bonus walk does not take an ability's own energy
    /// out of what its energy mana abilities may spend, so the bonus is counted
    /// for a tap that cannot be made (wrong, CR 118.10, 107.14, 106.12a).
    EnergyBonusNotReserved,
    /// "Whenever you get energy" hears an object's counter that has the energy
    /// counter's id (wrong, CR 107.14, 122.1).
    EnergyTriggerHearsObjectCounter,
    /// A replacement of getting energy hears every counter put on a seat, so
    /// it doubles poison too (wrong, CR 107.14, 122.1).
    EnergyReplHearsAnySeatCounter,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EnergyCostOfferedShort, "energy-cost-offered-short"),
    (M::EnergyCostTakesOne, "energy-cost-takes-one"),
    (M::ManaEnergyBudgetIgnored, "energy-budget-ignored"),
    (M::AbilityEnergyNotReserved, "energy-ability-not-reserved"),
    (M::EnergyAnyPaysOne, "energy-any-pays-one"),
    (M::EnergyBonusNotReserved, "energy-bonus-not-reserved"),
    (
        M::EnergyTriggerHearsObjectCounter,
        "energy-trigger-hears-object-counter",
    ),
    (
        M::EnergyReplHearsAnySeatCounter,
        "energy-repl-hears-any-seat-counter",
    ),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EnergyCostOfferedShort,
        &["107.14", "118.3", "602.2b", "118.12a"],
        &[
            "an-energy-cost-is-not-offered-without-the-energy",
            "a-real-energy-cost-takes-the-energy-it-names",
            "an-optional-energy-payment-is-not-asked-without-the-energy",
            "an-unless-energy-payment-is-not-asked-without-the-energy",
        ],
    ),
    (
        M::EnergyCostTakesOne,
        &["107.14", "602.2b", "118.12", "118.12a"],
        &[
            "an-energy-cost-is-not-offered-without-the-energy",
            "a-real-energy-cost-takes-the-energy-it-names",
            "a-real-optional-energy-payment-takes-what-it-names",
            "a-real-unless-energy-keeps-the-creature-when-paid",
            "a-real-required-energy-payment-that-cannot-be-made-returns-the-creature",
        ],
    ),
    (
        M::ManaEnergyBudgetIgnored,
        &["118.10", "107.14"],
        &["two-energy-lands-with-one-energy-make-one-mana"],
    ),
    (
        M::AbilityEnergyNotReserved,
        &["118.10", "107.14"],
        &["an-energy-ability-leaves-the-energy-its-own-mana-needs"],
    ),
    (
        M::EnergyAnyPaysOne,
        &["107.14", "107.1c"],
        &["a-real-payment-of-any-amount-of-energy-deals-that-much"],
    ),
    (
        M::EnergyBonusNotReserved,
        &["118.10", "107.14"],
        &["an-energy-ability-leaves-the-energy-a-tap-trigger-would-count"],
    ),
    (
        M::EnergyTriggerHearsObjectCounter,
        &["107.14"],
        &["a-loyalty-counter-is-not-an-energy-counter"],
    ),
    (
        M::EnergyReplHearsAnySeatCounter,
        &["107.14", "122.1"],
        &["a-real-doubler-of-energy-doubles-only-the-energy-its-controller-gets"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EnergyCostOfferedShort, "gx-core::control::activate"),
    (M::EnergyCostTakesOne, "gx-core::control::activate"),
    (M::ManaEnergyBudgetIgnored, "gx-core::control::activate"),
    (M::AbilityEnergyNotReserved, "gx-core::control::activate"),
    (M::EnergyAnyPaysOne, "gx-core::control::activate"),
    (M::EnergyBonusNotReserved, "gx-core::control::activate"),
    (M::EnergyTriggerHearsObjectCounter, "gx-core::trigger"),
    (M::EnergyReplHearsAnySeatCounter, "gx-core::replace"),
];
