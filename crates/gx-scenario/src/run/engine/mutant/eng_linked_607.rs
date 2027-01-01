// group: EngLinked607 + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_linked_607`: engine points for the
//! linked abilities of CR 607 that a made-up card shows (607.1b, 607.5a). A
//! variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Debug builds
//! only.

group! {
    EngLinked607;
    /// An object that made no choice reads the type another object chose, so
    /// a copy with the choosing ability but no choice of its own is bound by
    /// the original's (wrong, CR 607.5a).
    ChoiceBorrowedFromAnother,
    /// An ability on the back face of a double-faced permanent reads nothing
    /// of the choice made as its front face entered (wrong, CR 607.1b).
    BackFaceReadsNoChoice,
    /// The cards linked to a source are every card in exile, so a pick among
    /// the cards exiled with this offers a card another source exiled (wrong,
    /// CR 607.2a).
    LinkedSetEveryExiled,
    /// A permanent a copy effect gave other abilities adds mana of the colour
    /// chosen for the abilities it had as it entered (wrong, CR 607.5a).
    ChosenReadThroughACopy,
    /// An ability put on the stack by a copy whose choice is unlinked carries
    /// no mark of it, so it reads the choice made for the abilities its source
    /// had before (wrong, CR 607.5a).
    AbilityMadeUnlinkedUnmarked,
    /// An ability on the stack reads its choice by what its source is now, so
    /// a copy effect after it was activated takes its choice away (wrong,
    /// CR 607.2d, 113.7a).
    AbilityReadsSourceAsItIsNow,
    /// An emblem made after "choose a creature type" does not keep the type (wrong, CR 114.4,
    /// 607.2d).
    EmblemForgetsChosenType,
    /// A card name an ability chose as it resolves is not read by its later instructions, only a
    /// name its source chose (wrong, CR 608.2c, 201.2a).
    ResolutionNameUnread,
    /// A filter for the cards exiled with the source takes every card in exile (wrong, CR 607.2a).
    ExiledWithAny,
    /// A filter for the tokens created with the source takes every token (wrong, CR 607.2c).
    CreatedWithAnyToken,
    /// A source that has left the battlefield has no card exiled with it (wrong, CR 607.2a, 113.7a).
    ExiledWithForgetsTheGone,
    /// The links of an exiler that has left end at once, though a trigger of it still waits (wrong, CR
    /// 113.7a, 607.2a).
    LinksOfAGoneExilerFreed,
    /// A link that has ended keeps its row: a later object that the exiler's tag fits is taken for it, and
    /// the pool fills (wrong, CR 400.7, 607.2a).
    EndedLinksStay,
    /// An exiler that left and came back is taken for the one it was, so it still finds the cards that one
    /// exiled (wrong, CR 400.7, 607.2a).
    ExiledWithKeepsOldTag,
    /// A linked ability an object has from another card finds what the object's own exiled, and its own what
    /// that one exiled (wrong, CR 607.5).
    GainedLinkSharedWithOwn,
    /// The resolutions of an ability an object has from two cards are counted together (wrong, CR 607.5).
    GainedResolutionsShared,
    /// A copy of a gained ability on the stack is not linked to what the original is (wrong, CR 607.5,
    /// 707.10).
    CopiedAbilityForgetsItsOrigin,
    /// A gained permission to play the cards exiled with its source takes those the source's own ability
    /// exiled (wrong, CR 607.5a).
    GainedPermitForOwnExiles,
    /// The abilities a copy effect gives take the cards the object exiled before (wrong, CR 607.2a, 607.5).
    CopiedPairSharesExiles,
    /// The abilities that trigger as a copy leaves are taken for those of the card itself (wrong, CR 603.10a).
    LeftCopyNotKept,
    /// Two copy effects of the same card give one pair of linked abilities (wrong, CR 607.5).
    CopiedPairNamedByCard,
    /// A copy effect takes the number of an ended one whose pair still has cards in exile (wrong, CR 607.5).
    CopiedPairNumberedAsEnded,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ChoiceBorrowedFromAnother, "choice-borrowed-from-another"),
    (M::BackFaceReadsNoChoice, "back-face-reads-no-choice"),
    (M::LinkedSetEveryExiled, "linked-set-every-exiled"),
    (M::ChosenReadThroughACopy, "chosen-read-through-a-copy"),
    (
        M::AbilityMadeUnlinkedUnmarked,
        "ability-made-unlinked-unmarked",
    ),
    (
        M::AbilityReadsSourceAsItIsNow,
        "ability-reads-source-as-it-is-now",
    ),
    (M::EmblemForgetsChosenType, "emblem-forgets-chosen-type"),
    (M::ResolutionNameUnread, "name-of-the-resolution-unread"),
    (M::ExiledWithAny, "exiled-with-any"),
    (M::CreatedWithAnyToken, "created-with-any-token"),
    (
        M::ExiledWithForgetsTheGone,
        "exiled-with-source-must-be-there",
    ),
    (
        M::LinksOfAGoneExilerFreed,
        "links-of-a-gone-exiler-are-freed",
    ),
    (M::EndedLinksStay, "ended-links-stay"),
    (M::ExiledWithKeepsOldTag, "exiled-with-keeps-old-tag"),
    (M::GainedLinkSharedWithOwn, "gained-link-shared-with-own"),
    (
        M::GainedResolutionsShared,
        "gained-resolutions-shared-with-own",
    ),
    (
        M::CopiedAbilityForgetsItsOrigin,
        "copied-ability-forgets-its-origin",
    ),
    (
        M::GainedPermitForOwnExiles,
        "gained-permit-for-own-exiles",
    ),
    (M::CopiedPairSharesExiles, "copied-pair-shares-exiles"),
    (M::LeftCopyNotKept, "left-copy-not-kept"),
    (M::CopiedPairNamedByCard, "copied-pair-named-by-card"),
    (
        M::CopiedPairNumberedAsEnded,
        "copied-pair-numbered-as-an-ended-one",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// The scenarios with another card in exile beside those exiled with the source.
const EXILED_WITH: &[&str] = &[
    "a-real-artifact-copies-only-a-creature-card-exiled-with-it",
    "a-real-token-copy-has-only-the-cards-its-own-ability-exiled",
    "a-card-that-left-exile-and-was-exiled-again-is-not-exiled-with-the-artifact",
    "a-real-creature-that-leaves-gives-a-spirit-as-large-as-the-card-it-exiled",
    "a-real-creature-that-exiled-nothing-leaves-and-no-player-gets-a-token",
    "a-real-attacker-casts-the-spell-it-exiled-and-does-not-trigger-without-one",
    "a-real-enchantment-turns-over-at-the-third-creature-card-exiled-with-it",
    "a-real-artifact-turns-over-at-five-mana-values-among-the-cards-exiled-with-it",
    "a-real-dinosaur-buries-a-card-exiled-with-it-and-returns-the-rest",
    "a-real-ooze-dissolves-only-a-creature-card-exiled-with-it",
    "a-real-horror-drains-for-each-creature-card-exiled-with-it",
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GainedLinkSharedWithOwn,
        &["607.5"],
        &[
            "two-real-artifacts-that-give-the-same-pair-each-give-their-own",
            "a-real-creature-given-its-own-text-keeps-the-two-pairs-apart",
        ],
    ),
    (
        M::GainedResolutionsShared,
        &["607.5"],
        &["a-real-ability-given-by-two-cards-counts-the-resolutions-of-each-apart"],
    ),
    (
        M::CopiedAbilityForgetsItsOrigin,
        &["607.5", "707.10"],
        &[
            "a-copy-of-a-real-gained-ability-is-linked-to-the-same-card",
            "a-copy-of-a-real-given-ability-reads-the-count-of-the-same-ability",
        ],
    ),
    (
        M::CopiedPairSharesExiles,
        &["607.5"],
        &[
            "a-real-exiler-that-became-a-copy-does-not-give-back-what-it-exiled-before",
            "a-real-exiler-that-became-a-copy-of-its-own-card-does-not-give-back-what-it-exiled-before",
            "a-real-exiler-that-becomes-a-copy-of-itself-keeps-the-abilities-it-exiled-apart",
            "a-real-copy-counts-no-card-that-its-own-ability-exiled",
        ],
    ),
    (
        M::CopiedPairNumberedAsEnded,
        &["607.5"],
        &["a-real-artifact-that-is-a-copy-of-the-same-card-again-does-not-give-back-what-the-first-copy-exiled"],
    ),
    (
        M::CopiedPairNamedByCard,
        &["607.5"],
        &[
            "a-real-artifact-that-is-a-copy-of-the-same-card-again-does-not-give-back-what-the-first-copy-exiled",
            "a-real-artifact-made-a-copy-of-the-same-card-twice-in-a-turn-has-two-pairs",
        ],
    ),
    (
        M::LeftCopyNotKept,
        &["607.5"],
        &[
            "a-real-exiler-that-became-a-copy-does-not-give-back-what-it-exiled-before",
            "a-real-exiler-that-became-a-copy-of-its-own-card-does-not-give-back-what-it-exiled-before",
        ],
    ),
    (
        M::GainedPermitForOwnExiles,
        &["607.5a"],
        &["a-real-gained-permission-is-for-no-card-its-source-exiled-itself"],
    ),
    (
        M::ChoiceBorrowedFromAnother,
        &["607.5a"],
        &["a-copy-of-a-chosen-ability-has-no-choice-to-read"],
    ),
    (
        M::BackFaceReadsNoChoice,
        &["607.1b"],
        &["a-choice-on-the-front-face-is-read-by-the-back-face"],
    ),
    (
        M::LinkedSetEveryExiled,
        &["607.2a"],
        &["a-real-pick-among-cards-exiled-with-this-offers-only-its-own"],
    ),
    (
        M::ChosenReadThroughACopy,
        &["607.5a"],
        &[
            "a-copied-mana-ability-reads-no-colour-chosen-for-another-ability",
            "a-copied-static-reads-no-type-chosen-for-another-ability",
            "a-copied-anchored-ability-reads-no-word-chosen-for-another-ability",
            "a-copy-of-the-same-card-reads-no-type-chosen-before-it-became-the-copy",
        ],
    ),
    (
        M::AbilityMadeUnlinkedUnmarked,
        &["607.5a"],
        &[
            "a-real-ability-gained-as-a-copy-reads-no-type-chosen-before",
            "a-real-ability-gained-as-a-copy-reads-no-choice-after-its-source-left",
            "a-copied-trigger-reads-no-choice-after-its-source-left",
            "a-copy-of-an-ability-made-with-no-choice-has-none",
        ],
    ),
    (
        M::AbilityReadsSourceAsItIsNow,
        &["607.2d"],
        &["a-real-ability-activated-before-its-source-became-a-copy-reads-its-choice"],
    ),
    (
        M::EmblemForgetsChosenType,
        &["607.2d"],
        &["a-real-emblem-keeps-the-creature-type-chosen-as-it-was-made"],
    ),
    (
        M::ResolutionNameUnread,
        &["201.2a", "201.4a"],
        &[
            "a-real-chapter-searches-for-the-name-chosen-as-it-resolves",
            "a-real-ability-puts-every-revealed-card-of-the-chosen-creature-name-into-hand",
        ],
    ),
    (M::ExiledWithAny, &["607.2a"], EXILED_WITH),
    (M::CreatedWithAnyToken, &["607.2c"], CREATED_WITH),
    (
        M::ExiledWithForgetsTheGone,
        &["607.2a"],
        &[
            "a-real-artifact-destroyed-with-its-ability-on-the-stack-still-names-its-exiled-card",
            "a-real-creature-that-leaves-gives-a-spirit-as-large-as-the-card-it-exiled",
            "a-real-creature-that-exiled-nothing-leaves-and-no-player-gets-a-token",
        ],
    ),
    (
        M::LinksOfAGoneExilerFreed,
        &["607.2a"],
        &[
            "two-exilers-that-die-at-once-each-return-the-card-they-exiled",
            "two-real-exilers-of-two-players-that-leave-at-once-return-both-cards",
            "of-two-real-exilers-that-leave-at-once-one-whose-card-left-exile-returns-nothing",
        ],
    ),
    (
        M::ExiledWithKeepsOldTag,
        &["607.2a", "400.7"],
        &["a-returned-exiler-is-a-new-object-with-no-exiles"],
    ),
    (
        M::EndedLinksStay,
        &["607.2a"],
        &[
            "a-real-exiler-back-for-the-eighth-time-returns-no-card-of-its-first-life",
            "cards-exiled-for-good-by-exilers-that-are-gone-do-not-fill-the-links",
            "a-real-artifact-that-came-back-has-no-card-exiled-with-it",
        ],
    ),
];

/// The boards where a token that something else made stands beside those the source created.
const CREATED_WITH: &[&str] = &[
    "two-real-creatures-of-a-kind-each-exile-only-the-tokens-they-created",
    "a-real-creature-that-was-a-copy-for-a-turn-still-exiles-the-token-it-created",
    "a-real-enchantment-destroys-forty-tokens-it-created-and-no-other",
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ChoiceBorrowedFromAnother, "gx-core::chosen"),
    (M::BackFaceReadsNoChoice, "gx-core::target"),
    (M::LinkedSetEveryExiled, "gx-core::exec::linked"),
    (M::ChosenReadThroughACopy, "gx-core::chosen"),
    (M::AbilityMadeUnlinkedUnmarked, "gx-core::chosen"),
    (M::AbilityReadsSourceAsItIsNow, "gx-core::chosen"),
    (M::EmblemForgetsChosenType, "gx-core::exec"),
    (M::ResolutionNameUnread, "gx-core::chosen"),
    (M::ExiledWithAny, "gx-core::facts"),
    (M::CreatedWithAnyToken, "gx-core::facts"),
    (M::ExiledWithForgetsTheGone, "gx-core::facts"),
    (M::LinksOfAGoneExilerFreed, "gx-core::control::links"),
    (M::EndedLinksStay, "gx-core::control::links"),
    (M::ExiledWithKeepsOldTag, "gx-core::exec::linked"),
];
