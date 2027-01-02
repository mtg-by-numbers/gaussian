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
    /// Only the first of doubled tokens enters attached (wrong, CR 614.1a, 303.4f).
    DoubledNotAttached,
    /// Only the first of doubled Aura tokens is asked what it enchants (wrong, CR 303.4f).
    DoubledAuraAsksNoHost,
    /// Only the first of doubled tokens enters with its counters (wrong, CR 614.1a, 122.6).
    DoubledWithoutCounters,
    /// A permanent that is a copy looks for the token its replacement creates at its own card, not
    /// at the card it copies, and creates none (wrong, CR 707.2).
    RiderTokenOfOwnCard,
    /// Two replacement effects are taken for one ability twice when the cards of their sources are
    /// one card, whatever each is a copy of (wrong, CR 616.1, 707.2).
    CopiesAlikeByOwnCard,
    /// "The first time you would create tokens each turn" is every time (wrong, CR 614.1a).
    FirstEveryTime,
    /// A face-down permanent is not copied (wrong, CR 707.2, 708.2a).
    FaceDownHostNotCopied,
    /// A token copy of a double-faced card that is a copy has that card's own faces (wrong, CR 707.8a).
    HostCopyFacesForgotten,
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
    (M::DoubledNotAttached, "doubled-token-not-attached"),
    (M::DoubledAuraAsksNoHost, "doubled-aura-token-asks-no-host"),
    (M::DoubledWithoutCounters, "doubled-token-without-counters"),
    (M::RiderTokenOfOwnCard, "rider-token-of-own-card"),
    (M::CopiesAlikeByOwnCard, "copies-alike-by-own-card"),
    (M::FirstEveryTime, "first-tokens-every-time"),
    (M::FaceDownHostNotCopied, "face-down-host-not-copied"),
    (M::HostCopyFacesForgotten, "host-copy-faces-forgotten"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FaceDownHostNotCopied,
        &["708.2a"],
        &["a-real-aura-copies-a-face-down-host-as-it-lies"],
    ),
    (
        M::HostCopyFacesForgotten,
        &["707.8a"],
        &[
            "a-real-aura-copies-a-double-faced-host-that-is-a-copy",
            "a-real-double-faced-copys-token-waits-for-the-answer-to-another-aura",
        ],
    ),
    (
        M::FirstEveryTime,
        &["614.1a", "614.4"],
        &[
            "a-real-aura-copies-its-host-for-the-first-tokens-of-the-turn-alone",
            "a-real-equipment-that-came-after-the-first-tokens-waits-for-the-next-turn",
        ],
    ),
    (
        M::CopiesAlikeByOwnCard,
        &["616.1", "707.5"],
        &[
            "a-real-creature-and-a-copy-of-it-that-exile-the-dying-ask-nothing",
            "two-real-copies-of-different-creatures-that-exile-the-dying-ask-which-applies",
        ],
    ),
    (
        M::RiderTokenOfOwnCard,
        &["614.1a", "707.5"],
        &[
            "a-real-copy-of-a-creature-that-adds-a-token-adds-one",
            "a-real-copy-of-a-creature-that-creates-a-token-when-it-exiles-does-so",
            "a-real-copy-of-a-creature-that-exiles-the-dying-makes-its-token",
            "a-real-copy-of-a-creature-that-turns-damage-into-tokens-makes-them",
            "a-real-copy-of-one-of-each-kind-makes-each-kind",
            "a-real-copy-until-end-of-turn-changes-tokens-for-that-turn-alone",
        ],
    ),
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
            "real-tokens-for-two-deaths-get-one-additional-token",
            "real-tokens-for-damage-prevented-to-three-players-get-one-additional-token",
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
            "a-real-many-more-tokens-count-every-token-after-a-doubler",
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
        ],
    ),
    (
        M::DoubledNotAttached,
        &["614.1a"],
        &["a-real-aura-token-whose-creation-is-doubled-makes-two-attached-tokens"],
    ),
    (
        // This point is gx-core::replace's child-row copy, so it proves the
        // replacement-order row (616.1), not the host-question row (303.4f,
        // proven by TokenCopyHostNotChosen) on the Aura boards.
        M::DoubledAuraAsksNoHost,
        &["616.1"],
        &["a-real-rider-chosen-before-a-doubler-makes-two-auras-and-two-foods"],
    ),
    (
        M::DoubledWithoutCounters,
        &["614.1a"],
        &["a-real-token-that-enters-with-a-counter-is-doubled-with-it"],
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
    (M::DoubledNotAttached, "gx-core::replace"),
    (M::DoubledAuraAsksNoHost, "gx-core::replace"),
    (M::DoubledWithoutCounters, "gx-core::replace"),
    (M::RiderTokenOfOwnCard, "gx-core::replace"),
    (M::CopiesAlikeByOwnCard, "gx-core::replace"),
    (M::FirstEveryTime, "gx-core::replace::copy_host"),
    (M::FaceDownHostNotCopied, "gx-core::replace::copy_host"),
    (M::HostCopyFacesForgotten, "gx-core::replace::copy_host"),
];
