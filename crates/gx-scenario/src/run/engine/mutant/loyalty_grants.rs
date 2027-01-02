// group: LoyaltyGrants + HOMES + SCOPED + POINTS
//! Engine points: the freedoms some rules give with loyalty abilities (CR 606.3), behind
//! `gx_state::mutant::on("name")` in a debug build (docs/hld/16-scenarios.md, "Engine points").

group! {
    LoyaltyGrants;
    /// No rule lifts the timing of loyalty abilities (wrong, CR 606.3).
    AnyTimeForLoyaltyUnread,
    /// With two uses a turn there is no limit (wrong, CR 606.3).
    TwiceIsNoLimit,
    /// A second use needs no rule (wrong, CR 606.3).
    SecondLoyaltyUseNeedsNoRule,
    /// Two uses a turn are also uses at any time, and the other way round (wrong, CR 606.3).
    LoyaltyFreedomsAreOne,
    /// A freedom with one permanent's abilities is one with every permanent's (wrong, CR 606.3).
    LoyaltyFreedomIsOfEveryWalker,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AnyTimeForLoyaltyUnread, "loyalty-any-time-unread"),
    (M::TwiceIsNoLimit, "loyalty-twice-is-no-limit"),
    (M::SecondLoyaltyUseNeedsNoRule, "second-loyalty-use-needs-no-rule"),
    (M::LoyaltyFreedomsAreOne, "loyalty-freedoms-are-one"),
    (M::LoyaltyFreedomIsOfEveryWalker, "loyalty-freedom-is-of-every-walker"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AnyTimeForLoyaltyUnread,
        &["606.3"],
        &[
            "a-real-walker-is-used-in-the-turn-of-an-opponent",
            "a-real-ban-on-loyalty-abilities-beats-the-freedom-to-use-them-at-any-time",
            "a-real-emblem-lets-its-owner-use-walkers-at-any-time",
            "a-real-walker-is-used-at-any-time-only-in-the-turn-it-entered",
            "a-real-instant-lets-jace-planeswalkers-activate-at-instant-speed",
        ],
    ),
    (
        M::TwiceIsNoLimit,
        &["606.3"],
        &["a-real-permanent-lets-its-controllers-walkers-be-used-twice-a-turn"],
    ),
    (
        M::SecondLoyaltyUseNeedsNoRule,
        &["606.3"],
        &["a-real-freedom-of-a-second-use-ends-with-the-permanent-that-gives-it"],
    ),
    (
        M::LoyaltyFreedomsAreOne,
        &["606.3"],
        &[
            "a-real-permanent-lets-its-controllers-walkers-be-used-twice-a-turn",
            "a-real-walker-is-used-in-the-turn-of-an-opponent",
            "a-real-emblem-lets-its-owner-use-walkers-at-any-time",
        ],
    ),
    (
        M::LoyaltyFreedomIsOfEveryWalker,
        &["606.3"],
        &["a-real-walker-is-used-in-the-turn-of-an-opponent"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AnyTimeForLoyaltyUnread, "gx-core::control::activate"),
    (M::TwiceIsNoLimit, "gx-core::control::activate"),
    (M::SecondLoyaltyUseNeedsNoRule, "gx-core::control::activate"),
    (M::LoyaltyFreedomsAreOne, "gx-core::control::player_rules"),
    (M::LoyaltyFreedomIsOfEveryWalker, "gx-core::control::player_rules"),
];
