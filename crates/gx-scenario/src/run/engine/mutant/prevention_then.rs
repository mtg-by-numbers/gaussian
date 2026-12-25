// group: PreventionThen + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::prevention_then`: the engine points ([`POINTS`]) of a static prevention of
//! all the damage that is followed by gaining life, milling or exiling cards by
//! the amount prevented (issue 2726; CR 615.1, 615.5, 701.17a).

group! {
    PreventionThen;
    /// The damage is prevented and nothing follows it (wrong, CR 615.5).
    ThenDropped,
    /// What follows goes to the first seat, not the damaged player's
    /// controller (wrong, CR 615.5).
    ThenToFirstSeat,
    /// "Twice that many" cards read once (wrong, CR 615.5, 701.17a).
    MillOnce,
    /// The prevention of damage a source you control deals to an opponent
    /// is followed by nothing (wrong, CR 615.5).
    FromThenDropped,
    /// Only the damaged opponent mills, not each opponent (wrong, CR 615.5).
    FromDamagedOnly,
    /// One token is made however much damage was prevented (wrong, CR 615.5).
    FromTokenOnce,
    /// Two preventions in one batch count the same top cards of the library (wrong,
    /// CR 615.5; #6992).
    ThenSameCards,
    /// Cards are milled for damage prevented to a player who left (wrong, CR 614.6, 800.4a).
    MillForDamageThatIsGone,
    /// When a player leaves, the cards milled for the others are not the top ones (wrong, CR 701.17a).
    MillsLeaveAGap,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ThenDropped, "prevention-then-dropped"),
    (M::ThenToFirstSeat, "prevention-then-first-seat"),
    (M::MillOnce, "prevention-then-mill-once"),
    (M::FromThenDropped, "prevention-from-dropped"),
    (M::FromDamagedOnly, "prevention-from-damaged-only"),
    (M::FromTokenOnce, "prevention-from-token-once"),
    (M::ThenSameCards, "prevention-then-same-cards"),
    (M::MillForDamageThatIsGone, "mill-for-damage-that-is-gone"),
    (M::MillsLeaveAGap, "mills-leave-a-gap"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ThenDropped,
        &["615.5"],
        &[
            "a-real-prevention-of-noncombat-damage-to-you-gains-that-much-life",
            "a-real-prevention-of-damage-to-you-mills-twice-that-many-cards",
            "a-real-prevention-of-combat-damage-to-this-exiles-that-many-cards",
        ],
    ),
    (
        M::ThenToFirstSeat,
        &["615.5"],
        &["a-real-prevention-of-noncombat-damage-to-you-gains-that-much-life"],
    ),
    (
        M::MillOnce,
        &["701.17a"],
        &[
            "a-real-prevention-of-damage-to-you-mills-twice-that-many-cards",
            "cards-milled-for-a-player-who-leaves-stay-for-the-damage-that-found-the-library-empty",
        ],
    ),
    (
        M::FromThenDropped,
        &["615.5"],
        &[
            "a-real-prevention-of-damage-you-deal-to-an-opponent-mills-each-opponent",
            "a-real-prevention-of-spell-damage-you-deal-to-an-opponent-makes-a-token-for-each-damage",
        ],
    ),
    (
        M::FromDamagedOnly,
        &["615.5"],
        &["a-real-prevention-of-damage-you-deal-to-an-opponent-mills-each-opponent"],
    ),
    (
        M::FromTokenOnce,
        &["615.5"],
        &[
            "a-real-prevention-of-spell-damage-you-deal-to-an-opponent-makes-a-token-for-each-damage",
            "a-token-made-for-prevented-damage-is-the-token-the-card-names",
        ],
    ),
    (
        M::ThenSameCards,
        &["615.5"],
        &[
            "two-attackers-damage-prevented-at-once-mills-for-each",
            "two-attackers-damage-to-you-prevented-at-once-mills-until-the-library-is-empty",
        ],
    ),
    (
        M::MillForDamageThatIsGone,
        &["614.6", "800.4a"],
        &["nobody-mills-for-damage-prevented-to-a-player-who-leaves"],
    ),
    (
        M::MillsLeaveAGap,
        &["701.17a"],
        &["the-top-cards-are-milled-when-a-player-the-damage-was-prevented-for-leaves"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ThenDropped, "gx-core::replace"),
    (M::ThenToFirstSeat, "gx-core::replace"),
    (M::MillOnce, "gx-core::replace"),
    (M::FromThenDropped, "gx-core::replace"),
    (M::FromDamagedOnly, "gx-core::replace"),
    (M::FromTokenOnce, "gx-core::replace"),
    (M::ThenSameCards, "gx-core::replace"),
    (M::MillForDamageThatIsGone, "gx-core::replace::milled"),
    (M::MillsLeaveAGap, "gx-core::replace::milled"),
];
