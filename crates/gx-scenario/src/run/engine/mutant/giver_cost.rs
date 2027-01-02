// group: GiverCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::giver_cost`: wrong engines for a cost that takes the object that gave the
//! ability (CR 113.10, 201.5a, 602.2b).

group! {
    GiverCost;
    /// It takes the first object attached to the one with the ability (CR 201.5a, 400.7). Point
    /// `giver-cost-takes-the-first-attached`.
    TakesTheFirstAttached,
    /// A sacrifice takes a permanent another player controls (CR 701.21a). Point `sacrifice-cost-takes-anyones`.
    SacrificesAnyones,
    /// The creature with the ability deals the damage of the object that gave it (CR 201.5a, 120.2). Compile
    /// toggle `giver-damage-is-the-holders`.
    DamageIsTheHolders,
    /// The body of a given trigger that names its giver reads the ability's source instead of the
    /// object that gave it (CR 201.5a, 113.10). Compile toggle `giver-body-is-the-source`.
    BodyGiverIsTheSource,
    /// Only its controller can unattach it (CR 602.2b, 701.3d). Point `unattach-cost-needs-control`.
    UnattachNeedsControl,
    /// An unattached Equipment stays attached (CR 602.2b, 701.3d). Point `unattach-cost-does-nothing`.
    UnattachDoesNothing,
    /// An Equipment that a cost unattaches is given up for the mana (CR 118.3, 602.2b). Point `unattach-cost-not-kept`.
    UnattachedGivenUp,
    /// What gave the ability is listed to be given up for its mana (CR 118.3, 201.5a). Point `outer-giver-offered`.
    GiverGivenUpForMana,
    /// The payment search asks after each mana ability again which ability has the place of the one that is paid for,
    /// though it is announced (CR 602.2b, 113.7a). Point `ability-read-again-after-a-step`.
    AbilityReadAgainAfterAStep,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TakesTheFirstAttached, "giver-cost-takes-the-first-attached"),
    (M::SacrificesAnyones, "sacrifice-cost-takes-anyones"),
    (M::UnattachNeedsControl, "unattach-cost-needs-control"),
    (M::UnattachDoesNothing, "unattach-cost-does-nothing"),
    (M::UnattachedGivenUp, "unattach-cost-not-kept"),
    (M::GiverGivenUpForMana, "outer-giver-offered"),
    (M::AbilityReadAgainAfterAStep, "ability-read-again-after-a-step"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::DamageIsTheHolders => Some("giver-damage-is-the-holders"),
        M::BodyGiverIsTheSource => Some("giver-body-is-the-source"),
        _ => None,
    }
}

/// No wrong engine here is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TakesTheFirstAttached,
        &["201.5a"],
        &[
            "a-real-given-ability-sacrifices-the-equipment-that-gave-it-and-no-other",
            "a-real-given-ability-unattaches-the-equipment-that-gave-it-and-no-other",
        ],
    ),
    (
        M::SacrificesAnyones,
        &["701.21a"],
        &["a-real-given-ability-can-not-sacrifice-an-equipment-another-player-controls"],
    ),
    (
        M::DamageIsTheHolders,
        &["201.5a"],
        &["a-real-given-ability-sacrifices-the-equipment-that-gave-it-and-no-other"],
    ),
    (
        M::BodyGiverIsTheSource,
        &["201.5a"],
        &[
            "a-given-trigger-sacrifices-an-artifact-other-than-its-giver",
            "a-given-trigger-may-sacrifice-another-copy-of-its-giver",
            "a-given-trigger-only-its-giver-to-sacrifice-is-not-possible",
            "a-given-trigger-no-sacrifice-asks-no-target",
            "a-given-trigger-holder-gone-deals-its-last-known-power",
            "a-given-trigger-equipment-unattached-in-response",
            "a-given-trigger-holder-changes-controller-in-response",
            "a-craft-returns-the-transformed-giver-and-it-triggers",
        ],
    ),
    (
        M::UnattachNeedsControl,
        &["602.2b"],
        &["a-real-given-ability-unattaches-an-equipment-another-player-controls"],
    ),
    (
        M::UnattachDoesNothing,
        &["602.2b"],
        &["a-real-given-ability-unattaches-the-equipment-that-gave-it-and-no-other"],
    ),
    (
        M::UnattachedGivenUp,
        &["118.3"],
        &["a-real-equipment-is-not-given-up-for-the-mana-of-a-cost-that-unattaches-it"],
    ),
    (
        M::GiverGivenUpForMana,
        &["118.3", "201.5a"],
        &[
            "a-real-equipment-its-cost-sacrifices-is-not-given-up-for-the-mana",
            "a-real-equipment-its-cost-sacrifices-is-not-given-up-two-payments-further-in",
        ],
    ),
    (
        M::AbilityReadAgainAfterAStep,
        &["602.2b"],
        &[
            "a-real-given-ability-is-not-offered-once-its-equipment-is-given-up-for-its-mana",
            "a-real-given-ability-is-not-offered-beside-another-given-one",
            "a-real-given-ability-is-not-offered-under-two-taxes",
        ],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TakesTheFirstAttached, "gx-core::control::activate::costs::grant"),
    (M::SacrificesAnyones, "gx-core::control::activate::costs::yard"),
    (M::DamageIsTheHolders, "gx-compile::routine::damage"),
    (M::BodyGiverIsTheSource, "gx-compile::filter"),
    (M::UnattachNeedsControl, "gx-core::control::activate::costs::pick"),
    (M::UnattachDoesNothing, "gx-core::control::activate::costs::event"),
    (M::UnattachedGivenUp, "gx-core::control::question"),
    (M::GiverGivenUpForMana, "gx-core::control::activate::costs::outer"),
    (M::AbilityReadAgainAfterAStep, "gx-core::control::question::packed"),
];
