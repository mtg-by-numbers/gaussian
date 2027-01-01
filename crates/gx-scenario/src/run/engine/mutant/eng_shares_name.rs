// group: EngSharesName + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_shares_name`: the engine point of a
//! filter that keeps the objects with the name, a colour or a card type of an earlier
//! target (CR 201.2a, 105.2, 205.2a, 115.3). A variant is a one-line wrong branch
//! in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngSharesName;
    /// The power or mana value of an earlier target is read as 0 where a later one is compared with it
    /// (wrong, CR 601.2c, 115.3).
    TargetPropZero,
    /// The context holds no name for any earlier target, so a name filter
    /// matches no other object (wrong, CR 201.2a).
    SharesNameUnread,
    /// The context holds no colours or card types for any earlier target, so a
    /// filter for "shares a colour / a card type with" matches no object (wrong,
    /// CR 105.2, 205.2a).
    SharesSigUnread,
    /// A target the resolving object has moved has no name, colours or card types, not
    /// the ones it had as it left, so nothing shares one with it (wrong, CR 608.2h).
    DepartedTargetUnread,
    /// The filter's host is the ability's source itself, which is gone once it was
    /// sacrificed, so no creature takes "enchanted creature or one that shares a
    /// type with it" (wrong, CR 608.2h, 303.4).
    HostRefNamesSource,
    /// The host's creature types are not read, so only the host itself is taken
    /// (wrong, CR 205.3m).
    HostTypesUnread,
    /// A host that has left the battlefield has no creature types, not the ones it had as
    /// it left, so nothing shares one with it (wrong, CR 608.2h).
    DepartedHostUnread,
    /// An object with every creature type carries none to share (wrong, CR 702.73a).
    ChangelingTypesUnread,
    /// The creature types of the object a trigger's event is about are not read, so
    /// a candidate shares none with it (wrong, CR 205.3m, 603.2).
    EventTypesUnread,
    /// An event subject that has left the battlefield has no creature types, not the ones
    /// it had as it left (wrong, CR 603.10a, 608.2h).
    EventHeldUnread,
    /// The creature types of the ability's source are not read, so a candidate shares
    /// none with it (wrong, CR 205.3m).
    SourceTypesUnread,
    /// A source that has left the battlefield has no creature types, not the ones it
    /// had as it left (wrong, CR 205.3m, 608.2h).
    SourceHeldUnread,
    /// The object a routine chose or moved before is not read, so nothing shares a name, a colour or a
    /// card type with it (wrong, CR 201.2a, 105.2).
    HeldObjectUnread,
    /// The object a routine moved before is not the same object, so it is never excluded as the
    /// one already handled (wrong, CR 400.7, 608.2c).
    HeldIdentityUnread,
    /// The objects of the filter's set are not read, so a candidate has nothing in common with any of
    /// them (wrong, CR 109.3, 201.2a, 205.3).
    SharedSetUnread,
    /// "The same name as another" of a set is said of the object itself, so of every one that has a name
    /// (wrong, CR 201.2a).
    SharedSetCountsItself,
    /// "A card exiled with this" is any card in exile (wrong, CR 607.2a).
    LinkedSetIsAllExile,
    /// The colours of the permanents are not read, so no colour is the most common
    /// (wrong, CR 105.1, 105.2).
    CommonColourUnread,
    /// Of colours tied for most common only the first counts (wrong, CR 105.1: "or a
    /// color tied for most common").
    CommonColourTieFirst,
    /// "A creature you control" counts the creatures of every seat (wrong, CR 109.4).
    CommonColourAnyController,
    /// Two targets that shared a creature type when chosen share one still, whatever the first
    /// last was before it left (wrong, CR 608.2b, 608.2h).
    LeftTargetTypesNotKept,
    /// A target that left with no creature type is taken for one nobody asked about, so the
    /// other shares a type with it (wrong, CR 608.2h).
    TypelessTargetForgotten,
    /// A copy may take one card for both targets of a word whose two targets must share a type (wrong,
    /// CR 115.3).
    PairTakesOneCardTwice,
    /// A target that left has no creature type to share, whatever it last was (wrong, CR 608.2h).
    LeftTargetSharesNone,
    /// A card that left, came back and left again is read with the types of both objects it was
    /// (wrong, CR 400.7).
    LeftTypesOfTheCard,
    /// The first of two such targets is illegal once the second has left (wrong, CR 608.2b).
    GoneTargetTakesTheOther,
    /// Of two such targets only a first one that left is compared as it last was (wrong, CR 608.2h).
    LeftSecondTargetNotCompared,
    /// The last-known controller of a target that left before resolution is not recorded under
    /// `LEFT_CONTROLLER`, so the other target of a same-controller pair becomes illegal (wrong,
    /// CR 608.2b, 608.2h).
    LeftTargetControllerNotKept,
    /// The controller of an illegal target still on the battlefield (e.g. gained hexproof or
    /// phased out) is not read for a same-controller pair, so nothing happens to the remaining
    /// legal target (wrong, CR 608.2b).
    DeadLiveTargetControllerUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TargetPropZero, "target-prop-reads-zero"),
    (M::SharesNameUnread, "shares-name-unread"),
    (M::SharesSigUnread, "shares-sig-unread"),
    (M::DepartedTargetUnread, "departed-target-shares-nothing"),
    (M::HostRefNamesSource, "host-ref-names-source"),
    (M::HostTypesUnread, "host-types-unread"),
    (M::DepartedHostUnread, "departed-host-types-unread"),
    (M::ChangelingTypesUnread, "changeling-types-unread"),
    (M::EventTypesUnread, "event-ref-types-unread"),
    (M::EventHeldUnread, "event-ref-held-unread"),
    (M::SourceTypesUnread, "source-ref-types-unread"),
    (M::SourceHeldUnread, "source-ref-held-unread"),
    (M::HeldObjectUnread, "held-object-unread"),
    (M::HeldIdentityUnread, "held-identity-unread"),
    (M::SharedSetUnread, "shared-set-unread"),
    (M::SharedSetCountsItself, "shared-set-counts-itself"),
    (M::LinkedSetIsAllExile, "linked-set-is-all-exile"),
    (M::CommonColourUnread, "common-colour-unread"),
    (M::CommonColourTieFirst, "common-colour-tie-first"),
    (M::CommonColourAnyController, "common-colour-any-controller"),
    (M::LeftTargetTypesNotKept, "left-target-types-not-kept"),
    (M::TypelessTargetForgotten, "typeless-target-forgotten"),
    (M::PairTakesOneCardTwice, "pair-takes-one-card-twice"),
    (M::LeftTargetSharesNone, "left-target-shares-none"),
    (M::LeftTypesOfTheCard, "left-types-of-the-card"),
    (M::GoneTargetTakesTheOther, "gone-target-takes-the-other"),
    (M::LeftSecondTargetNotCompared, "left-second-target-not-compared"),
    (M::LeftTargetControllerNotKept, "left-target-controller-not-kept"),
    (M::DeadLiveTargetControllerUnread, "dead-live-target-controller-unread"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TargetPropZero,
        &["601.2c"],
        &[
            "a-real-swap-takes-a-creature-no-stronger-than-the-one-it-gives",
            "a-real-trade-does-not-offer-a-permanent-nothing-can-be-had-for",
        ],
    ),
    (
        M::SharesNameUnread,
        &["609.1"],
        &["a-real-destroy-with-the-same-name-takes-every-copy-of-the-target"],
    ),
    (
        M::SharesSigUnread,
        &["105.2"],
        &["a-real-destroy-takes-each-enchantment-that-shares-a-colour-with-the-target"],
    ),
    (
        M::DepartedTargetUnread,
        &["608.2h"],
        &[
            "a-real-counterspell-lets-a-spell-that-shares-a-type-with-the-countered-one-be-cast",
            "a-real-bottomed-permanent-is-compared-by-the-types-it-had",
        ],
    ),
    (
        M::HostRefNamesSource,
        &["205.3m", "608.2h"],
        &["a-real-sacrificed-aura-pumps-each-creature-sharing-a-type-with-its-host"],
    ),
    (
        M::HostTypesUnread,
        &["205.3m", "608.2h"],
        &["a-real-sacrificed-aura-pumps-each-creature-sharing-a-type-with-its-host"],
    ),
    (
        M::DepartedHostUnread,
        &["608.2h"],
        &[
            "a-real-sacrificed-aura-pumps-by-the-types-of-a-host-that-was-destroyed",
            "a-real-sacrificed-aura-pumps-by-the-types-of-a-host-returned-to-hand",
            "a-real-upkeep-trigger-of-an-aura-reads-the-types-of-a-host-that-died",
        ],
    ),
    (
        M::ChangelingTypesUnread,
        &["205.3m", "608.2h"],
        &["a-real-sacrificed-aura-pumps-each-creature-sharing-a-type-with-its-host"],
    ),
    (
        M::EventTypesUnread,
        &["205.3m"],
        &["a-real-attack-trigger-pumps-per-attacker-sharing-a-type"],
    ),
    (
        M::EventHeldUnread,
        &["205.3m"],
        &["a-real-dying-creature-reveals-a-card-sharing-its-type"],
    ),
    (
        M::EventHeldUnread,
        &["608.2h"],
        &["a-real-artifact-returns-a-permanent-of-a-type-of-the-one-that-is-gone"],
    ),
    (
        M::SourceTypesUnread,
        &["205.3m"],
        &[
            "a-real-attack-trigger-counts-creatures-sharing-a-type-with-its-source",
            "a-real-commander-draws-only-for-a-spell-of-a-creature-type-of-its-own",
        ],
    ),
    (
        M::SourceHeldUnread,
        &["205.3m", "608.2h"],
        &["a-real-attack-trigger-counts-creatures-sharing-a-type-with-its-source-as-it-left"],
    ),
    (
        M::SharedSetUnread,
        &["201.2a", "205.3i", "205.3m"],
        &[
            "a-real-chapter-targets-only-a-creature-named-as-no-token-its-controller-has",
            "a-real-look-puts-a-card-onto-the-battlefield-only-if-a-permanent-has-its-name",
            "a-real-look-takes-only-a-creature-of-no-creature-type-its-controller-has",
            "a-real-reveal-buries-a-card-named-as-one-in-the-graveyard-and-draws-another",
            "a-real-search-finds-only-a-land-with-no-land-type-of-the-lands-its-controller-has",
            "a-real-enchantment-destroys-each-permanent-named-as-another-and-no-lone-one",
            "a-real-enchantment-draws-only-for-a-creature-named-as-no-other",
            "a-real-enchantment-draws-nothing-once-the-creature-lies-in-the-graveyard-under-its-own-name",
            "a-real-enchantment-gains-a-counter-only-for-a-spell-named-as-a-card-in-the-graveyard",
            "a-real-enchantment-ignores-a-creature-that-came-as-another-of-its-player",
        ],
    ),
    (
        M::SharedSetUnread,
        &["607.2a"],
        &[
            "a-real-creature-counters-only-a-spell-named-as-a-card-it-exiled",
            "a-real-enchantment-gains-life-only-for-a-spell-named-as-the-card-it-exiled",
            "a-real-trigger-on-a-land-with-the-exiled-cards-name-hurts-its-controller",
        ],
    ),
    (
        M::LinkedSetIsAllExile,
        &["607.2a"],
        &[
            "a-real-creature-counters-only-a-spell-named-as-a-card-it-exiled",
            "a-real-enchantment-gains-life-only-for-a-spell-named-as-the-card-it-exiled",
            "a-real-trigger-on-a-land-with-the-exiled-cards-name-hurts-its-controller",
        ],
    ),
    (
        M::SharedSetCountsItself,
        &["201.2a"],
        &[
            "a-real-enchantment-destroys-each-permanent-named-as-another-and-no-lone-one",
            "a-real-enchantment-draws-only-for-a-creature-named-as-no-other",
        ],
    ),
    (
        M::HeldObjectUnread,
        &["205.3m"],
        &[
            "a-real-half-deals-damage-to-each-creature-that-shares-a-type-with-its-target",
            "a-real-half-deals-damage-to-every-typed-creature-when-its-target-has-all-types",
        ],
    ),
    (
        M::HeldObjectUnread,
        &["105.2"],
        &["a-real-ability-prevents-damage-only-if-the-target-shares-a-colour-with-the-chosen-permanent"],
    ),
    (
        M::HeldIdentityUnread,
        &["603.6c"],
        &[
            "a-real-artifact-imprints-exiles-and-copies-6ebdc9f3",
            "a-real-artifact-two-copies-each-may-exile-its-own-6ebdc9f3",
        ],
    ),
    (
        M::EventTypesUnread,
        &["105.2", "205.2a"],
        &[
            "a-real-trigger-destroys-each-creature-that-shares-a-colour-with-the-one-that-entered",
            "a-real-trigger-has-each-opponent-sacrifice-a-permanent-that-shares-a-card-type",
            "a-real-look-at-the-top-card-takes-it-only-if-it-shares-a-card-type-with-what-entered",
        ],
    ),
    (
        M::EventHeldUnread,
        &["608.2h"],
        &[
            "a-real-trigger-compares-colours-with-a-creature-that-died-before-it-resolved",
            "real-reins-return-attached-to-a-creature-of-the-type-that-died",
        ],
    ),
    (
        M::CommonColourUnread,
        &["105.2"],
        &["a-real-bounce-spell-takes-a-permanent-of-the-most-common-colour"],
    ),
    (
        M::CommonColourTieFirst,
        &["105.1"],
        &["a-real-bounce-spell-takes-a-permanent-of-a-colour-tied-for-most-common"],
    ),
    (
        M::CommonColourAnyController,
        &["105.2"],
        &["a-real-counterspell-ignores-a-creature-of-another-seat-or-another-colour"],
    ),
    (
        M::LeftTargetTypesNotKept,
        &["608.2h"],
        &[
            "a-copy-reads-the-types-its-gone-target-last-had",
            "a-creature-that-died-with-no-creature-type-shares-none",
            "a-target-that-left-shares-only-the-types-it-last-had",
        ],
    ),
    (
        M::TypelessTargetForgotten,
        &["608.2h"],
        &["a-creature-that-died-with-no-creature-type-shares-none"],
    ),
    (
        M::PairTakesOneCardTwice,
        &["707.10c"],
        &["a-copy-changes-its-gone-target-only-to-one-its-other-goes-with"],
    ),
    (
        M::LeftTargetSharesNone,
        &["608.2h"],
        &[
            "a-card-that-came-back-and-left-again-has-the-types-of-each-object",
            "a-changeling-that-left-shares-a-type-with-any-creature",
            "a-creature-that-died-as-it-was-chosen-still-shares-its-type",
            "a-target-that-left-with-a-given-type-still-shares-it",
        ],
    ),
    (
        M::LeftTypesOfTheCard,
        &["400.7"],
        &["a-card-that-came-back-and-left-again-has-the-types-of-each-object"],
    ),
    (
        M::GoneTargetTakesTheOther,
        &["608.2h"],
        &["the-first-of-two-targets-is-returned-though-the-second-left"],
    ),
    (
        M::LeftSecondTargetNotCompared,
        &["608.2h"],
        &["a-second-target-that-left-shares-only-the-types-it-last-had"],
    ),
    (
        M::LeftTargetControllerNotKept,
        &["608.2h"],
        &[
            "a-real-same-opponent-pair-deals-five-when-first-target-left",
            "a-real-same-controller-pair-exiles-one-and-pumps-other-or-exiles-survivor",
            "a-real-same-controller-pair-sacrifices-one-and-bounces-other",
            "a-real-same-controller-pair-sacrifices-one-when-first-left",
        ],
    ),
    (
        M::DeadLiveTargetControllerUnread,
        &["608.2h"],
        &["a-real-same-opponent-pair-resolves-when-first-gains-hexproof-or-phases-out"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TargetPropZero, "gx-core::filter_cx::targets"),
    (M::SharesNameUnread, "gx-core::filter_cx::targets::fill_names"),
    (M::SharesSigUnread, "gx-core::filter_cx::targets::fill_names"),
    (M::DepartedTargetUnread, "gx-core::filter_cx::targets::fill_names"),
    (M::HostRefNamesSource, "gx-core::filter_cx::host::fill"),
    (M::HostTypesUnread, "gx-core::filter_cx::host::fill"),
    (M::DepartedHostUnread, "gx-core::filter_cx::host::fill"),
    (M::ChangelingTypesUnread, "gx-view::chars::subtype::creature_types_of"),
    (M::EventTypesUnread, "gx-core::filter_cx::event_ref::fill"),
    (M::EventHeldUnread, "gx-core::filter_cx::event_ref::fill"),
    (M::SourceTypesUnread, "gx-core::filter_cx::source_ref::fill"),
    (M::SourceHeldUnread, "gx-core::filter_cx::source_ref::fill"),
    (M::SharedSetCountsItself, "gx-core::filter_cx::shared::ask"),
    (M::LinkedSetIsAllExile, "gx-view::chars::shared::with_linked"),
    (M::HeldObjectUnread, "gx-core::filter_cx::event_ref::fill_held"),
    (M::HeldIdentityUnread, "gx-core::filter_cx::event_ref::fill_held"),
    (M::CommonColourUnread, "gx-core::filter_cx::common_colour::fill"),
    (M::CommonColourTieFirst, "gx-view::chars::colour"),
    (M::CommonColourAnyController, "gx-core::filter_cx::common_colour::fill"),
    (M::LeftTargetTypesNotKept, "gx-core::act::left_types"),
    (M::TypelessTargetForgotten, "gx-core::act::left_types"),
    (M::PairTakesOneCardTwice, "gx-core::control::cast::shared"),
    (M::LeftTargetSharesNone, "gx-core::act::left_types"),
    (M::LeftTypesOfTheCard, "gx-core::act::left_types"),
    (M::GoneTargetTakesTheOther, "gx-core::control::cast::shared"),
    (M::LeftSecondTargetNotCompared, "gx-core::filter_cx::targets"),
    (M::LeftTargetControllerNotKept, "gx-core::act::left_types"),
    (M::DeadLiveTargetControllerUnread, "gx-core::exec::each"),
];
