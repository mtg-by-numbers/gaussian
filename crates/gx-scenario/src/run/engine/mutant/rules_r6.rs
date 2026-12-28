//! `gx-scenario::run::engine::mutant::rules_r6`: engine points for the rules
//! chunk on CR 112, 113, 602, 708 and 729 (spells, abilities, the zones an
//! ability works in, who controls it on the stack, a face-down copy and the
//! rad ability). A variant is a one-line wrong branch
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    RulesR6;
    /// A copy of a spell is controlled by the original's controller, not by
    /// the player who put it on the stack (wrong, CR 112.2).
    CopyKeepsOriginalController,
    /// An activated ability on the stack is controlled by its source's owner,
    /// not by the player who activated it (wrong, CR 113.8).
    ActivatedAbilityOwnerControls,
    /// A card's own "this spell costs less" does not work in the hand it is
    /// cast from, so the listing prices it at its full cost (wrong, CR 113.6e).
    OwnReductionNotInHand,
    /// A face-down permanent that becomes a copy shows the copied values at
    /// once instead of keeping its face-down profile (wrong, CR 708.10).
    FaceDownCopyShowsCopiedValues,
    /// The rad ability takes 1 life and one rad counter for every card it
    /// mills, a land included (wrong, CR 729.1: "for each nonland card").
    RadPaysForEveryMilledCard,
    /// An ability any player may activate is offered and admitted to its
    /// controller alone (wrong, CR 602.2).
    AnyPlayerControllerOnly,
    /// "Only your opponents may activate" is offered and admitted to the controller too (wrong,
    /// CR 602.2, 102.3).
    OpponentsOnlyControllerToo,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CopyKeepsOriginalController, "copy-keeps-original-controller"),
    (M::ActivatedAbilityOwnerControls, "activated-ability-owner-controls"),
    (M::OwnReductionNotInHand, "own-reduction-not-in-hand"),
    (M::FaceDownCopyShowsCopiedValues, "face-down-copy-shows-copied-values"),
    (M::RadPaysForEveryMilledCard, "rad-pays-for-every-milled-card"),
    (M::AnyPlayerControllerOnly, "any-player-controller-only"),
    (M::OpponentsOnlyControllerToo, "opponents-only-controller-too"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CopyKeepsOriginalController,
        &["112.2"],
        &["a-copy-of-a-spell-is-controlled-by-the-player-who-put-it-on-the-stack"],
    ),
    (
        M::ActivatedAbilityOwnerControls,
        &["113.8"],
        &["an-activated-ability-is-controlled-by-the-player-who-activated-it"],
    ),
    (
        M::OwnReductionNotInHand,
        &["113.6e"],
        &["a-cost-reducer-in-hand-reduces-only-its-own-spell"],
    ),
    (
        M::FaceDownCopyShowsCopiedValues,
        &["708.10"],
        &["a-face-down-permanent-that-becomes-a-copy-stays-face-down"],
    ),
    // Showing the copy on a face-down permanent is applying 1b before 1a
    // (CR 613.2): the scenario that orders the two sublayers fails on it.
    (
        M::FaceDownCopyShowsCopiedValues,
        &["613.2"],
        &["copy-effects-apply-in-timestamp-order-before-face-down"],
    ),
    (
        M::RadPaysForEveryMilledCard,
        &["729.1"],
        &["rad-counters-mill-at-the-precombat-main"],
    ),
    (
        M::AnyPlayerControllerOnly,
        &["602.2"],
        &["any-player-may-activate-an-ability-that-says-so"],
    ),
    (
        M::OpponentsOnlyControllerToo,
        &["102.3"],
        &[
            "a-real-only-an-opponent-may-take-the-goat-and-then-only-the-old-controller",
            "a-real-the-aura-controller-may-not-pay-its-own-ransom",
            "a-real-the-aura-is-not-its-own-controllers-to-destroy",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopyKeepsOriginalController, "gx-state::event::emit::copies"),
    (M::ActivatedAbilityOwnerControls, "gx-core::control::activate::identity"),
    (M::OwnReductionNotInHand, "gx-core::control::cast::origin"),
    (M::FaceDownCopyShowsCopiedValues, "gx-view::chars::copy"),
    (M::RadPaysForEveryMilledCard, "gx-core::control::rad"),
    (M::AnyPlayerControllerOnly, "gx-core::control::activate::others"),
    (M::OpponentsOnlyControllerToo, "gx-core::control::activate::costs::requires"),
];
