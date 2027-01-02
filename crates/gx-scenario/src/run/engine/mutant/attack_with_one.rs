// group: AttackWithOne + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::attack_with_one`: wrong engines of the rule that a player attacks with
//! at least one creature each combat if able (CR 508.1d, 802.3a).

group! {
    AttackWithOne;
    /// Nobody has to attack (wrong, CR 508.1d).
    NobodyHasToAttack,
    /// An attack on any player obeys a rule about one of them (wrong, CR 802.3a).
    AttackOnAnybodyObeys,
    /// A creature first obeys the most of its own requirements (wrong, CR 508.1d: the number of all of them counts).
    OwnRequirementsFirst,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NobodyHasToAttack, "attack-with-one-unread"),
    (M::AttackOnAnybodyObeys, "attack-with-one-anybody"),
    (M::OwnRequirementsFirst, "attack-with-one-own-first"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NobodyHasToAttack,
        &["802.3a"],
        &[
            "a-real-creature-has-each-opponent-attack-somebody-with-one-creature",
            "a-real-enchantment-has-each-opponent-attack-its-controller-with-one-creature",
            "two-real-enchantments-are-obeyed-by-one-attack-on-each-of-their-controllers",
            "a-real-goaded-creature-may-attack-the-player-a-rule-has-somebody-attack",
        ],
    ),
    (
        M::AttackOnAnybodyObeys,
        &["802.3a"],
        &[
            "a-real-enchantment-has-each-opponent-attack-its-controller-with-one-creature",
            "two-real-enchantments-are-obeyed-by-one-attack-on-each-of-their-controllers",
        ],
    ),
    (
        M::OwnRequirementsFirst,
        &["802.3a"],
        &["a-real-goaded-creature-may-attack-the-player-a-rule-has-somebody-attack"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NobodyHasToAttack, "gx-core::control::combat::with_one"),
    (M::AttackOnAnybodyObeys, "gx-core::control::combat::with_one"),
    (M::OwnRequirementsFirst, "gx-core::control::combat::with_one"),
];
