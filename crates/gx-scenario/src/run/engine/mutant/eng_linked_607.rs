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
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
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
];
