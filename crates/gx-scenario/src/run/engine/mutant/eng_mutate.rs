// group: EngMutate + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_mutate`: the engine points for mutate and merged permanents
//! (CR 702.140, 731). A variant is a one-line wrong branch behind `gx_state::mutant::on("name")`
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngMutate;
    /// The mutating spell goes on top though its controller said under (wrong, CR 702.140c).
    MutateAlwaysOver,
    /// A mutating creature spell whose target is illegal leaves the stack with nothing done (wrong, CR
    /// 702.140b).
    MutateIllegalTargetRemoved,
    /// A Human is a target of a mutating spell (wrong, CR 702.140a).
    MutateTakesAHuman,
    /// The target is a creature of the caster, not of the owner of the spell (wrong, CR 702.140a).
    MutateTargetOfTheCaster,
    /// A merged permanent has the abilities of its top card alone (wrong, CR 702.140e).
    MergedLowerAbilitiesDropped,
    /// A face-down permanent stays so under a face-up card (wrong, CR 731.2e).
    MergedOverStaysFaceDown,
    /// What finds the cards of a merged permanent that left finds two of them at most (wrong, CR 731.3c).
    MergedCardsFoundTwoAtMost,
    /// The card that a permanent entered as counts as a time that it mutated (wrong, CR 702.140c).
    TimesMutatedCountsTheFirstCard,
    /// A creature that left is said to have never mutated (wrong, CR 608.2h).
    LeftCreatureNeverMutated,
    /// The cards of a merged permanent go into the library as they lay, and nobody is asked (wrong, CR
    /// 731.3a).
    TuckedCardsKeepTheirOrder,
    /// Four or more cards of a merged permanent keep their order in the library when a commander among them goes to
    /// the command zone (wrong, CR 731.3a, 903.9c).
    ManyTuckedBesideACommanderKeepOrder,
    /// Turning a merged permanent over turns its top card alone (wrong, CR 731.2i).
    OnlyTheTopPartTurns,
    /// A copy of a merged permanent has the abilities of its top card alone (wrong, CR 707.2, 702.140e).
    CopyOfAMergedHasItsTopAlone,
    /// A creature that entered as a copy is merged with as the card it is, not as what it copies (wrong, CR
    /// 613.2a).
    MergeForgetsTheCopy,
    /// What the lower cards of a merged permanent print that no activated ability is, a keyword with a
    /// number, a quality or what they do to what enters, is not read (wrong, CR 702.140e).
    LowerTextsUnread,
    /// What an exception gave a copy that a card is merged over is gone (wrong, CR 702.140e, 707.9a).
    CopyUnderAMergeLosesItsException,
    /// A copy of a merged permanent enters as its top card alone says (wrong, CR 702.140e, 707.2).
    CopyEntersByTheTopCard,
    /// No card is found to have mutate (wrong, CR 702.140a).
    CardWithMutateUnread,
    /// A card that is cast from the graveyard for its mutate cost is cast for its mana cost (wrong, CR
    /// 702.140a).
    YardMutateAtTheManaCost,
    /// An exile until a number of cards are found stops at the first (wrong, CR 107.3c).
    ExileUntilManyFindsOne,
    /// An ability of a lower card that defines a size adds to the size of the card on top (wrong, CR
    /// 604.3a, 613.4a).
    MergedSizeAddsToTheTop,
    /// What counts the permanents that moved counts each card of a melded or merged one (wrong, CR 713.8e,
    /// 731.3).
    MergedPermanentMovesAsMany,
    /// A set that is to gather one card of a melded or merged permanent gathers each (wrong, CR 713.8e, 731.3).
    SetGathersEachMergedCard,
    /// The one card that a set gathers of a merged permanent is its commander, which is put into the command zone and
    /// not where the others go (wrong, CR 903.9c).
    GatheredCardIsTheCommander,
    /// What a spell keeps of a target that left has the card on top of it alone (wrong, CR 608.2h,
    /// 702.140e).
    TargetImageForgetsItsPatch,
    /// An effect that replaces where a card is put does nothing to a card merged under a token (wrong, CR
    /// 731.3e).
    CardUnderATokenNotReplaced,
    /// A card merged with a creature that is a copy until end of turn does not show before the copy effect
    /// ends (wrong, CR 613.2a).
    MergeUnderACopyThatEnds,
    /// An ability of a lower card that says which colours it has, devoid among them, is not read (wrong, CR
    /// 604.3a, 702.114a).
    MergedLowerColoursUnread,
    /// A merged token with a commander among its cards is no commander (wrong, CR 903.3c).
    CommanderUnderATokenForgotten,
    /// A lower card that is a copy whose exception says its size or its colours has the copied ability that defines
    /// them (wrong, CR 707.9d).
    MergedLowerCopyKeepsDefiningAbility,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MutateAlwaysOver, "mutate-always-over"),
    (M::MutateIllegalTargetRemoved, "mutate-illegal-target-removed"),
    (M::MutateTargetOfTheCaster, "mutate-target-of-the-caster"),
    (M::MergedLowerAbilitiesDropped, "merged-lower-abilities-dropped"),
    (M::MergedOverStaysFaceDown, "merged-over-stays-face-down"),
    (M::MergedCardsFoundTwoAtMost, "merged-cards-found-two-at-most"),
    (M::TimesMutatedCountsTheFirstCard, "times-mutated-counts-the-first-card"),
    (M::LeftCreatureNeverMutated, "left-creature-never-mutated"),
    (M::TuckedCardsKeepTheirOrder, "tucked-cards-keep-their-order"),
    (M::ManyTuckedBesideACommanderKeepOrder, "many-tucked-beside-a-commander-keep-order"),
    (M::OnlyTheTopPartTurns, "only-the-top-part-turns"),
    (M::CopyOfAMergedHasItsTopAlone, "copy-of-a-merged-has-its-top-alone"),
    (M::MergeForgetsTheCopy, "merge-forgets-the-copy"),
    (M::LowerTextsUnread, "merged-lower-texts-unread"),
    (M::CopyUnderAMergeLosesItsException, "merge-drops-a-copys-exception"),
    (M::CopyEntersByTheTopCard, "copy-enters-by-the-top-card"),
    (M::CardWithMutateUnread, "family-filter-mutate-unread"),
    (M::MergedSizeAddsToTheTop, "merged-size-adds-to-the-top"),
    (M::MergedPermanentMovesAsMany, "merged-permanent-moves-as-many"),
    (M::SetGathersEachMergedCard, "set-gathers-each-merged-card"),
    (M::GatheredCardIsTheCommander, "gathered-card-is-the-commander"),
    (M::TargetImageForgetsItsPatch, "target-image-forgets-its-patch"),
    (M::CardUnderATokenNotReplaced, "card-under-a-token-not-replaced"),
    (M::MergeUnderACopyThatEnds, "merge-under-a-copy-that-ends"),
    (M::MergedLowerColoursUnread, "merged-lower-colours-unread"),
    (M::CommanderUnderATokenForgotten, "commander-under-a-token-forgotten"),
    (M::MergedLowerCopyKeepsDefiningAbility, "merged-lower-copy-keeps-defining-ability"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::MutateTakesAHuman => Some("mutate-takes-a-human"),
        M::YardMutateAtTheManaCost => Some("yard-mutate-at-the-mana-cost"),
        M::ExileUntilManyFindsOne => Some("exile-until-many-finds-one"),
        _ => None,
    }
}

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MutateAlwaysOver,
        &["702.140c"],
        &["a-real-mutating-spell-goes-under-and-the-creature-gains-its-abilities"],
    ),
    (
        M::MutateIllegalTargetRemoved,
        &["702.140b"],
        &["a-real-mutating-spell-whose-creature-is-gone-enters-as-a-creature"],
    ),
    (
        M::MutateTakesAHuman,
        &["702.140a"],
        &["a-real-mutating-spell-asks-for-a-creature-of-its-owner-that-is-no-human"],
    ),
    (
        M::MutateTargetOfTheCaster,
        &["702.140a"],
        &["a-real-mutating-spell-cast-by-another-player-asks-for-a-creature-of-its-owner"],
    ),
    (
        M::MergedLowerAbilitiesDropped,
        &["702.140e"],
        &["a-real-linked-ability-under-a-merged-card-still-finds-the-cards-it-exiled", "a-real-once-each-turn-ability-used-before-a-merge-is-not-offered-again-that-turn", "a-real-creature-under-a-mutating-spell-still-pays-with-its-mana-ability"],
    ),
    (
        M::MergedOverStaysFaceDown,
        &["731.2e"],
        &["a-real-card-merged-over-a-face-down-creature-turns-it-face-up"],
    ),
    (
        M::MergedCardsFoundTwoAtMost,
        &["731.3c"],
        &["a-real-return-to-the-hand-takes-all-three-cards-of-a-merged-permanent-that-died"],
    ),
    (
        M::TimesMutatedCountsTheFirstCard,
        &["702.140c"],
        &["a-real-creature-that-mutated-twice-counts-both-times"],
    ),
    (
        M::LeftCreatureNeverMutated,
        &["608.2h"],
        &["a-real-ability-counts-how-often-a-creature-that-left-had-mutated"],
    ),
    (
        M::TuckedCardsKeepTheirOrder,
        &["731.3a"],
        &["a-real-merged-permanent-put-on-top-of-the-library-goes-there-in-its-owners-order", "a-real-merged-commander-put-on-top-of-the-library-leaves-the-order-of-the-others"],
    ),
    (
        M::ManyTuckedBesideACommanderKeepOrder,
        &["731.3a"],
        &["a-real-merged-commander-of-five-cards-put-on-top-of-the-library-leaves-the-order-of-the-others"],
    ),
    (
        M::OnlyTheTopPartTurns,
        &["731.2i"],
        &["a-real-merged-permanent-that-transforms-turns-its-double-faced-card-under-another"],
    ),
    (
        M::CopyOfAMergedHasItsTopAlone,
        &["702.140e"],
        &["a-real-token-copy-of-a-merged-creature-has-the-abilities-of-both-cards", "a-real-clone-of-a-merged-creature-has-the-abilities-of-both-cards", "a-real-merged-creature-that-died-is-copied-with-the-abilities-of-both-cards", "a-real-clone-of-a-token-copy-of-a-merged-creature-has-the-abilities-of-both-cards"],
    ),
    (
        M::MergeForgetsTheCopy,
        &["613.2a"],
        &["a-real-card-merged-over-a-clone-has-the-abilities-of-what-it-copies", "a-real-card-merged-under-a-clone-leaves-what-it-copies-on-top"],
    ),
    (
        M::LowerTextsUnread,
        &["702.140e"],
        &["a-real-ward-of-a-card-under-a-merged-card-asks-for-its-price", "a-real-toxic-of-a-card-under-a-merged-card-poisons", "a-real-quality-of-a-card-under-a-merged-card-bars-a-black-spell", "a-real-protection-of-a-card-under-a-merged-card-bars-a-spell-of-two-colours", "a-real-counter-that-a-card-under-a-merged-card-gives-is-on-what-enters-next", "a-real-creature-over-a-card-with-abilities-is-no-creature-with-no-abilities"],
    ),
    (
        M::CopyUnderAMergeLosesItsException,
        &["707.9a"],
        &["a-real-token-with-an-exception-keeps-what-it-gives-under-a-merged-card"],
    ),
    (
        M::CopyEntersByTheTopCard,
        &["702.140e"],
        &["a-real-token-copy-of-a-merged-creature-enters-with-the-counter-of-the-card-under-it", "a-real-token-copy-of-a-merged-creature-enters-with-the-tribute-of-the-card-under-it", "a-real-clone-of-a-merged-creature-enters-with-the-riot-of-the-card-under-it", "a-real-clone-of-a-merged-creature-enters-with-the-devour-of-the-card-under-it"],
    ),
    (
        M::CardWithMutateUnread,
        &["702.140a"],
        &["a-real-return-of-a-card-with-mutate-finds-no-other-creature-card", "a-real-creature-that-dies-as-it-deals-damage-returns-a-card-it-was-merged-with"],
    ),
    (
        M::YardMutateAtTheManaCost,
        &["702.140a"],
        &["a-real-card-cast-from-the-graveyard-for-its-mutate-cost-merges", "a-real-card-in-the-graveyard-is-not-cast-for-its-mutate-cost-without-a-creature", "a-real-card-cast-from-the-graveyard-for-its-mutate-cost-whose-creature-is-gone-enters", "a-real-card-with-another-permission-is-cast-from-the-graveyard-for-either-cost"],
    ),
    (
        M::ExileUntilManyFindsOne,
        &["107.3c"],
        &["a-real-exile-until-as-many-permanent-cards-as-the-creature-mutated-puts-them", "a-real-exile-until-more-permanent-cards-than-there-are-exiles-the-library"],
    ),
    (
        M::MergedSizeAddsToTheTop,
        &["604.3a"],
        &["a-real-card-merged-over-a-creature-whose-text-sets-its-size-is-as-big-as-that-text-says"],
    ),
    (
        M::MergedPermanentMovesAsMany,
        &["713.8e"],
        &["a-real-sweeper-counts-a-merged-permanent-as-one-creature-destroyed", "a-real-sweeper-counts-a-melded-permanent-as-one-creature-destroyed"],
    ),
    (
        M::SetGathersEachMergedCard,
        &["713.8e", "731.3"],
        &["a-real-return-to-the-hand-counts-a-merged-permanent-as-one-permanent-returned", "a-real-return-to-the-hand-counts-a-melded-permanent-as-one-permanent-returned"],
    ),
    (
        M::GatheredCardIsTheCommander,
        &["903.9c"],
        &["a-real-return-to-the-hand-counts-a-melded-commander-put-into-the-command-zone", "a-real-return-to-the-hand-counts-a-permanent-of-three-cards-with-a-commander-once"],
    ),
    (
        M::TargetImageForgetsItsPatch,
        &["608.2h"],
        &["a-real-spell-copies-the-merged-creature-it-exiled"],
    ),
    (
        M::CardUnderATokenNotReplaced,
        &["731.3e"],
        &["a-real-effect-exiles-the-card-under-a-merged-token-in-place-of-the-graveyard"],
    ),
    (
        M::MergeUnderACopyThatEnds,
        &["613.2a"],
        &["a-real-card-merged-over-a-creature-that-is-a-copy-until-end-of-turn-stays-as-the-copy-ends", "a-real-card-merged-over-one-of-many-creatures-that-are-copies-until-end-of-turn"],
    ),
    (
        M::MergedLowerCopyKeepsDefiningAbility,
        &["707.9d"],
        &["a-real-green-copy-of-a-devoid-card-under-a-merged-card-does-not-make-it-colourless", "a-real-small-copy-of-a-card-that-sets-its-size-under-two-merged-cards-does-not-set-it"],
    ),
    (
        M::MergedLowerColoursUnread,
        &["604.3a"],
        &["a-real-devoid-card-under-a-merged-card-leaves-the-creature-colourless", "a-real-card-of-all-colours-under-a-merged-card-gives-it-each-colour"],
    ),
    (
        M::CommanderUnderATokenForgotten,
        &["903.3c"],
        &["a-real-commander-under-a-merged-token-that-dies-may-go-home", "a-real-commander-under-a-merged-token-that-is-returned-may-go-home", "a-real-commander-under-a-merged-token-put-into-the-library-may-go-home", "a-real-commander-under-a-merged-token-that-is-exiled-in-place-of-the-graveyard-may-go-home"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MutateAlwaysOver, "gx-core::control::resolve"),
    (M::MutateIllegalTargetRemoved, "gx-core::control::resolve"),
    (M::MutateTakesAHuman, "gx-compile::bestow"),
    (M::MutateTargetOfTheCaster, "gx-core::control::cast"),
    (M::MergedLowerAbilitiesDropped, "gx-view::chars"),
    (M::MergedOverStaysFaceDown, "gx-state::event::emit::pile"),
    (M::MergedCardsFoundTwoAtMost, "gx-core::exec"),
    (M::TimesMutatedCountsTheFirstCard, "gx-state::event::emit::pile"),
    (M::LeftCreatureNeverMutated, "gx-core::act::lki"),
    (M::TuckedCardsKeepTheirOrder, "gx-core::control::replace"),
    (M::ManyTuckedBesideACommanderKeepOrder, "gx-core::control::replace"),
    (M::OnlyTheTopPartTurns, "gx-state::event::emit::pile"),
    (M::CopyOfAMergedHasItsTopAlone, "gx-core::exec"),
    (M::MergeForgetsTheCopy, "gx-core::control::resolve"),
    (M::LowerTextsUnread, "gx-view::chars"),
    (M::CopyUnderAMergeLosesItsException, "gx-state::event::emit::patch"),
    (M::CopyEntersByTheTopCard, "gx-core::act::entering"),
    (M::CardWithMutateUnread, "gx-view::chars"),
    (M::YardMutateAtTheManaCost, "gx-compile::casting"),
    (M::ExileUntilManyFindsOne, "gx-compile::routine"),
    (M::MergedSizeAddsToTheTop, "gx-view::chars"),
    (M::MergedPermanentMovesAsMany, "gx-core::exec"),
    (M::SetGathersEachMergedCard, "gx-state::event::emit::pile"),
    (M::GatheredCardIsTheCommander, "gx-state::event::emit::pile"),
    (M::TargetImageForgetsItsPatch, "gx-state::event::emit::target_lki"),
    (M::CardUnderATokenNotReplaced, "gx-core::replace"),
    (M::MergeUnderACopyThatEnds, "gx-state::event::emit::pile"),
    (M::MergedLowerColoursUnread, "gx-view::chars"),
    (M::CommanderUnderATokenForgotten, "gx-state::event::emit::commander"),
    (M::MergedLowerCopyKeepsDefiningAbility, "gx-view::chars"),
];
