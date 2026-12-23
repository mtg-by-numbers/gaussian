// group: TokenChange + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::token_change`: the engine points
//! ([`POINTS`]) of a replacement that changes the tokens a player creates
//! (issue 4800; CR 614.1a, 111.1).

group! {
    TokenChange;
    /// A rider token ("plus an additional token", "that many ... instead") is
    /// never made (wrong, CR 614.1a).
    RiderDropped,
    /// "Plus an additional token" adds one for each token the effect makes, not
    /// one for the event (wrong, CR 614.1a, 614.5).
    PlusForEachRow,
    /// A doubler makes no copy of a creation: the count stays (wrong, CR
    /// 614.1a, 111.1).
    CopyNotMade,
    /// A kind-limited replacement meets every token, whatever kind it is (wrong,
    /// CR 111.1, 614.1a).
    KindIgnored,
    /// A replacement of the tokens a player creates meets the tokens another
    /// player creates (wrong, CR 111.2, 614.1a).
    AnyCreator,
    /// "That many" extra tokens add one, not as many as the event makes (wrong,
    /// CR 614.1a).
    ThatManyIsOne,
    /// A declined optional token replacement still makes its token (wrong, CR
    /// 614.1a, 616.1).
    MayDeclinedApplies,
    /// An optional token replacement is asked once for each token the effect
    /// makes, not once for the event (wrong, CR 614.1a, 616.1).
    MayAskedForEachRow,
    /// An optional token replacement changes only the token it was asked at,
    /// not every token the event makes (wrong, CR 614.1a).
    MaySwapsOneRow,
    /// An optional token replacement with two faces is applied again for the
    /// second face once the first is taken (wrong, CR 614.1a).
    MayFacesNotUsed,
    /// A doubler cloning an extra token drops its extra-token mark so copy-only
    /// readers treat the doubled extra as a copy (wrong, CR 614.1a, 616.1).
    RepeatDropsExtra,
    /// An added token enters untapped although the effect makes its tokens
    /// tapped (wrong, CR 614.6).
    AddedUntapped,
    /// Another replacement's "enters tapped" is carried to an added token it
    /// does not meet (wrong, CR 614.12).
    AddedTakesReplacedTapped,
    /// An "enters tapped" replacement that met the tokens does not meet the
    /// added one (wrong, CR 614.12).
    AddedNotMetByTapping,
    /// An "enters tapped" replacement applies to a token that already enters
    /// tapped, and its order with another is asked (wrong, CR 614.6, 616.1).
    TappingMeetsTapped,
    /// An "enters tapped" replacement is left out for a token that enters
    /// tapped though an "enters untapped" one also applies (wrong, CR 616.1).
    TappingSkippedBesideUntapping,
    /// The "enters tapped" of the token itself is read as the effect's word, so
    /// the added token enters tapped too (wrong, CR 614.1d, 614.12).
    AddedTakesOwnTapped,
    /// An effect that makes a token tapped is not heard for the added token
    /// when the made one also has "enters tapped" itself (wrong, CR 614.1a).
    EffectTappedBesideOwnLost,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RiderDropped, "token-rider-dropped"),
    (M::PlusForEachRow, "token-plus-for-each-row"),
    (M::CopyNotMade, "token-copy-not-made"),
    (M::KindIgnored, "token-kind-ignored"),
    (M::AnyCreator, "token-created-any-creator"),
    (M::ThatManyIsOne, "token-that-many-is-one"),
    (M::MayDeclinedApplies, "token-may-declined-applies"),
    (M::MayAskedForEachRow, "token-may-asked-for-each-row"),
    (M::MaySwapsOneRow, "token-may-swaps-one-row"),
    (M::MayFacesNotUsed, "token-may-faces-not-used"),
    (M::RepeatDropsExtra, "token-repeat-drops-extra"),
    (M::AddedUntapped, "added-token-untapped"),
    (M::AddedTakesReplacedTapped, "added-token-takes-replaced-tapped"),
    (M::AddedNotMetByTapping, "added-token-not-met-by-tapping"),
    (M::TappingMeetsTapped, "tapping-meets-tapped-token"),
    (
        M::TappingSkippedBesideUntapping,
        "tapping-skipped-beside-untapping",
    ),
    (M::AddedTakesOwnTapped, "added-token-takes-own-tapped"),
    (
        M::EffectTappedBesideOwnLost,
        "effect-tapped-beside-own-lost",
    ),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RiderDropped,
        &["614.1a"],
        &[
            "an-extra-token-replacement-adds-one-token-to-the-event",
            "a-token-replacement-makes-the-other-token-in-place-of-the-event-tokens",
            "a-token-replacement-adds-one-of-each-kind-for-each-token",
            "a-doubler-and-a-one-of-each-replacement-make-a-set-for-each-doubled-token",
        ],
    ),
    (
        M::PlusForEachRow,
        &["614.1a"],
        &[
            "an-extra-token-replacement-adds-one-token-to-the-event",
            "a-doubler-and-a-one-of-each-replacement-make-a-set-for-each-doubled-token",
        ],
    ),
    (
        M::CopyNotMade,
        &["614.1a"],
        &[
            "a-token-doubler-makes-twice-the-tokens",
            "an-extra-token-keeps-the-attacking-flag-of-the-original",
        ],
    ),
    (
        M::KindIgnored,
        &["614.1a"],
        &["a-kind-limited-token-replacement-skips-another-kind-of-token"],
    ),
    (
        M::AnyCreator,
        &["614.1a"],
        &["a-token-replacement-skips-the-tokens-another-player-creates"],
    ),
    (
        M::ThatManyIsOne,
        &["614.1a"],
        &[
            "a-that-many-token-replacement-adds-as-many-as-the-event-makes",
            "a-doubler-and-a-one-of-each-replacement-make-a-set-for-each-doubled-token",
        ],
    ),
    (
        M::MayDeclinedApplies,
        &["614.1a"],
        &["an-optional-token-replacement-declined-leaves-the-tokens-as-made"],
    ),
    (
        M::MayAskedForEachRow,
        &["614.1a"],
        &["an-optional-token-replacement-declined-leaves-the-tokens-as-made"],
    ),
    (
        M::MaySwapsOneRow,
        &["614.1a"],
        &["an-optional-token-replacement-is-one-choice-for-the-event"],
    ),
    (
        M::MayFacesNotUsed,
        &["614.1a"],
        &["a-token-replacement-with-two-faces-takes-one-for-the-event"],
    ),
    (
        M::RepeatDropsExtra,
        &["614.1a", "616.1", "702.116a"],
        &["a-myriad-extra-token-doubled-in-the-same-event-is-still-not-a-copy"],
    ),
    (
        M::AddedUntapped,
        &["614.1a"],
        &[
            "a-real-added-token-of-another-kind-enters-tapped-like-the-tokens-the-effect-makes",
            "a-real-added-token-attacks-and-is-tapped-like-the-tokens-the-effect-makes",
            "a-real-added-token-is-tapped-when-the-effect-and-a-replacement-tap-the-others",
        ],
    ),
    (
        M::AddedTakesReplacedTapped,
        &["614.1a"],
        &["a-real-added-token-is-not-tapped-by-a-replacement-that-taps-only-the-others"],
    ),
    (
        M::AddedNotMetByTapping,
        &["614.1a"],
        &["a-real-added-creature-token-is-tapped-by-the-replacement-that-taps-the-others"],
    ),
    (
        M::TappingMeetsTapped,
        &["614.1a"],
        &["a-real-added-token-is-tapped-when-the-effect-and-a-replacement-tap-the-others"],
    ),
    (
        M::TappingSkippedBesideUntapping,
        &["616.1"],
        &[
            "a-real-tapped-token-enters-untapped-when-the-untapping-replacement-is-last",
            "a-real-tapped-token-enters-tapped-when-the-tapping-replacement-is-last",
        ],
    ),
    (
        M::EffectTappedBesideOwnLost,
        &["614.1a"],
        &["a-real-added-token-is-tapped-when-the-effect-taps-a-copy-that-enters-tapped"],
    ),
    (
        M::AddedTakesOwnTapped,
        &["614.12"],
        &[
            "a-real-added-token-is-untapped-beside-a-token-copy-that-enters-tapped",
            "a-real-added-token-is-untapped-beside-a-token-copy-tapped-twice",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RiderDropped, "gx-core::replace"),
    (M::PlusForEachRow, "gx-core::replace"),
    (M::CopyNotMade, "gx-core::replace"),
    (M::KindIgnored, "gx-core::replace"),
    (M::AnyCreator, "gx-core::replace"),
    (M::ThatManyIsOne, "gx-core::replace"),
    (M::MayDeclinedApplies, "gx-core::replace"),
    (M::MayAskedForEachRow, "gx-core::replace"),
    (M::MaySwapsOneRow, "gx-core::replace"),
    (M::MayFacesNotUsed, "gx-core::replace"),
    (M::RepeatDropsExtra, "gx-core::replace"),
    (M::AddedUntapped, "gx-core::replace"),
    (M::AddedTakesReplacedTapped, "gx-core::replace"),
    (M::AddedNotMetByTapping, "gx-core::replace"),
    (M::TappingMeetsTapped, "gx-core::replace"),
    (M::TappingSkippedBesideUntapping, "gx-core::replace"),
    (M::AddedTakesOwnTapped, "gx-core::replace"),
    (M::EffectTappedBesideOwnLost, "gx-core::act::entering"),
];
