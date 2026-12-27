// group: DamageBody + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::damage_body`: the engine points ([`POINTS`]) of what a
//! permanent does in place of damage or of a draw, or after preventing all the damage (issue 7753; CR 614.6, 615.5).

group! {
    DamageBody;
    /// The damage is replaced or prevented, and nothing is done for it (wrong, CR 614.6, 615.5).
    BodyDropped,
    /// Counters put for damage of several sources at one time are an event for each (wrong,
    /// CR 614.5, 700.1).
    BodyPerSource,
    /// Two of them may share the damage of several sources at one time (wrong, CR 616.1).
    ChosenPerSource,
    /// The draw is replaced, and nothing is done for it (wrong, CR 614.6).
    DrawBodyDropped,
    /// A card drawn before the draw step is the first one drawn in it (wrong, CR 504.1).
    EarlierDrawIsFirst,
    /// A number read as the damage would be dealt is 0: none is added or prevented (wrong, CR
    /// 614.1a, 615.1).
    BodyNumberIgnored,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BodyDropped, "replaced-damage-body-dropped"),
    (M::BodyPerSource, "replaced-damage-body-per-source"),
    (M::ChosenPerSource, "replaced-damage-body-chosen-per-source"),
    (M::DrawBodyDropped, "replaced-draw-body-dropped"),
    (M::EarlierDrawIsFirst, "draw-before-the-step-is-its-first"),
    (M::BodyNumberIgnored, "replaced-damage-body-number-ignored"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BodyDropped,
        &["614.6", "615.5"],
        &[
            "a-real-creature-gets-counters-instead-of-damage",
            "two-real-attackers-mill-instead-of-dealing-combat-damage",
            "a-real-artifact-exiles-a-players-library-instead-of-damage",
            "a-real-creature-trades-counters-for-tokens-as-its-damage-is-prevented",
        ],
    ),
    (
        M::BodyPerSource,
        &["614.5"],
        &["a-real-creature-blocked-by-two-gets-its-counters-in-one-event"],
    ),
    (
        M::ChosenPerSource,
        &["616.1"],
        &["one-of-two-real-enchantments-takes-all-the-damage-of-one-time"],
    ),
    (
        M::DrawBodyDropped,
        &["614.6"],
        &[
            "a-real-creature-draws-in-place-of-each-draw-of-an-opponent",
            "a-real-creature-makes-a-token-in-place-of-each-draw-of-an-opponent",
        ],
    ),
    (
        M::EarlierDrawIsFirst,
        &["504.1"],
        &["cards-drawn-in-the-upkeep-are-not-the-first-of-the-draw-step"],
    ),
    (
        M::BodyNumberIgnored,
        &["614.1a", "615.1"],
        &[
            "a-real-creature-adds-its-power-to-the-noncombat-damage-of-your-sources",
            "a-real-enchantment-adds-its-counters-to-the-damage-of-your-sources",
            "a-real-equipment-prevents-as-much-damage-as-you-have-creatures",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BodyDropped, "gx-core::replace::body"),
    (M::BodyPerSource, "gx-core::replace::body"),
    (M::ChosenPerSource, "gx-core::replace::body"),
    (M::DrawBodyDropped, "gx-core::replace::body"),
    (M::EarlierDrawIsFirst, "gx-core::control::step::draws"),
    (M::BodyNumberIgnored, "gx-core::replace::body"),
];
