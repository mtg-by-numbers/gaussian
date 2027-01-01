// group: GivenSet + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::given_set`: the engine points ([`POINTS`]) for an object that has all activated
//! abilities of the permanents of a set (CR 113.10, 613.1f, 613.8a).

group! {
    GivenSet;
    /// What a member is given by a newer effect is not there to give (wrong, CR 613.8a).
    GivenBeforeRead,
    /// A permanent with the source's name gives too (wrong, CR 201.2a).
    NamesakeGives,
    /// The +1/+1 counter that the set asks for is not asked for (wrong, CR 122.1a).
    CounterUnread,
    /// The supertype that the set asks for is not asked for (wrong, CR 205.4a).
    SupertypeUnread,
    /// A mana ability that a member has by its land type alone is not given (wrong, CR 305.6).
    TypeManaNotGiven,
    /// Two that take from sets go by their timestamps, though one takes from the other (wrong, CR 613.8a).
    SetsByTimestampAlone,
    /// The one that takes goes before the one it takes from (wrong, CR 613.8a).
    SetWaitsForWhoTakes,
    /// One whose holder is in the set is waited for though it would give nothing (wrong, CR 613.8a).
    SetWaitsForEmptyGift,
    /// One that would give only after another has given to it is waited for at once (wrong, CR 613.8a).
    SetGiftLookedAhead,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::GivenBeforeRead,
        "set-read-before-what-its-members-are-given",
    ),
    (M::NamesakeGives, "set-namesake-gives"),
    (M::CounterUnread, "set-counter-unread"),
    (M::SupertypeUnread, "set-supertype-unread"),
    (M::TypeManaNotGiven, "set-type-mana-not-given"),
    (M::SetsByTimestampAlone, "sets-given-by-timestamp-alone"),
    (M::SetWaitsForWhoTakes, "set-waits-for-who-takes-from-it"),
    (M::SetWaitsForEmptyGift, "set-waits-for-an-empty-gift"),
    (M::SetGiftLookedAhead, "set-gift-looked-ahead"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GivenBeforeRead,
        &["613.8a"],
        &["a-real-creature-takes-an-ability-given-later-to-a-legendary-creature"],
    ),
    (
        M::NamesakeGives,
        &["201.2a"],
        &["a-real-artifact-creature-takes-nothing-from-one-of-its-own-name"],
    ),
    (
        M::CounterUnread,
        &["122.1a"],
        &["a-real-ooze-has-the-abilities-of-each-other-creature-with-a-counter"],
    ),
    (
        M::SupertypeUnread,
        &["205.4a"],
        &["a-real-creature-has-the-abilities-of-your-legendary-creatures"],
    ),
    (
        M::TypeManaNotGiven,
        &["305.6"],
        &[
            "a-real-ooze-takes-the-mana-ability-of-a-land-type-a-creature-has-gained",
            "a-real-ooze-does-not-take-the-mana-of-a-land-type-that-is-gone",
        ],
    ),
    (
        M::SetsByTimestampAlone,
        &["613.8a"],
        &[
            "a-real-creature-older-than-the-one-it-takes-from-still-takes-all",
            "three-real-takers-in-a-chain-ooze-then-mimic-then-band",
            "three-real-takers-in-a-chain-mimic-then-band-then-ooze",
        ],
    ),
    (
        M::SetWaitsForWhoTakes,
        &["613.8a"],
        &[
            "a-real-creature-newer-than-the-one-it-takes-from-takes-all",
            "three-real-takers-in-a-chain-mimic-then-ooze-then-band",
        ],
    ),
    (
        M::SetWaitsForEmptyGift,
        &["613.8a"],
        &[
            "a-real-creature-older-waits-for-one-that-gives-it-nothing-back",
        ],
    ),
    (
        M::SetGiftLookedAhead,
        &["613.8a"],
        &[
            "three-real-takers-in-a-chain-band-then-ooze-then-mimic",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GivenBeforeRead, "gx-view::ce"),
    (M::NamesakeGives, "gx-view::chars::granted::of_set"),
    (M::CounterUnread, "gx-view::chars::granted::of_set"),
    (M::SupertypeUnread, "gx-view::chars::granted::of_set"),
    (M::TypeManaNotGiven, "gx-view::chars::granted::of_set"),
    (M::SetsByTimestampAlone, "gx-view::chars::dep::abilities"),
    (M::SetWaitsForWhoTakes, "gx-view::chars::dep::abilities"),
    (M::SetWaitsForEmptyGift, "gx-view::chars::dep::abilities"),
    (M::SetGiftLookedAhead, "gx-view::chars::dep::abilities"),
];
