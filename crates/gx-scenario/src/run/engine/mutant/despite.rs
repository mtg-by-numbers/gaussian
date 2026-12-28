// group: Despite + HOMES + SCOPED + POINTS
//! Engine points: a creature blocks as though an evasion ability were not in the way (CR 509.1b, 609.4),
//! behind `gx_state::mutant::on("name")` in a debug build (docs/hld/16-scenarios.md, "Engine points").

group! {
    Despite;
    /// No creature passes over landwalk (wrong, CR 609.4).
    LandwalkNotPassedOver,
    /// The creatures that may pass over it are read as the attackers (wrong, CR 509.1b).
    PasserReadOnTheAttacker,
    /// A check for one evasion ability passes over them all (wrong, CR 609.4).
    DespiteLiftsEveryBar,
    /// "As though they didn't have shadow" is read as "as though it had shadow" (wrong, CR 702.28b).
    NoShadowReadAsOwnShadow,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LandwalkNotPassedOver, "despite-unread"),
    (M::PasserReadOnTheAttacker, "despite-read-on-the-attacker"),
    (M::DespiteLiftsEveryBar, "despite-lifts-every-bar"),
    (M::NoShadowReadAsOwnShadow, "no-shadow-read-as-own-shadow"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LandwalkNotPassedOver,
        &["609.4"],
        &[
            "a-real-gate-lets-swampwalkers-be-blocked-and-no-other-walker",
            "a-real-aura-lets-its-creature-block-every-walker",
            "a-real-permanent-lets-islandwalkers-be-blocked-1dc51112",
            "a-real-permanent-lets-islandwalkers-be-blocked-fb966147",
            "a-real-permanent-lets-plainswalkers-be-blocked-232d7613",
            "a-real-permanent-lets-swampwalkers-be-blocked-537162d5",
            "a-real-permanent-lets-forestwalkers-be-blocked-6a7d6bb7",
            "a-real-permanent-lets-mountainwalkers-be-blocked-6d03297b",
            "a-real-permanent-lets-plainswalkers-be-blocked-59258149",
            "a-real-walker-that-can-be-blocked-has-to-be",
            "two-real-creatures-block-a-walker-with-menace",
            "a-real-blocker-as-though-it-had-shadow-976968c5",
            "a-real-blocker-as-though-it-had-shadow-ae42f803",
            "a-real-wall-blocks-shadow-as-though-it-were-not-there",
            "a-real-aura-lets-its-creature-block-shadow",
            "a-real-aura-that-left-lets-nothing-block-shadow",
            "two-real-permissions-each-lift-their-own-bar",
        ],
    ),
    (
        M::PasserReadOnTheAttacker,
        &["609.4"],
        &["a-real-aura-lets-its-creature-block-every-walker"],
    ),
    (
        M::DespiteLiftsEveryBar,
        &["609.4"],
        &["two-real-permissions-each-lift-their-own-bar"],
    ),
    (
        M::NoShadowReadAsOwnShadow,
        &["609.4"],
        &[
            "a-real-wall-blocks-shadow-as-though-it-were-not-there",
            "a-real-aura-lets-its-creature-block-shadow",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LandwalkNotPassedOver, "gx-core::control::combat"),
    (M::PasserReadOnTheAttacker, "gx-core::control::combat"),
    (M::DespiteLiftsEveryBar, "gx-core::control::combat"),
    (M::NoShadowReadAsOwnShadow, "gx-core::control::combat"),
];
