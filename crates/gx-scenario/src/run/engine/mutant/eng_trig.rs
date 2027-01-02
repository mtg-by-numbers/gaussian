//! `gx-scenario::run::engine::mutant::eng_trig`: engine points for triggered
//! abilities (CR 603.6b) and the madness trigger (CR 702.35a, 702.35b). A variant is a one-line wrong branch in `gx-core`
//! abilities (CR 603.6b, 603.10a). A variant is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only. To add one: a variant, a `POINTS` row, a
//! `SCOPED` row, a `HOMES` row and the `on(..)` call site.

group! {
    EngTrig;
    /// The after-write trigger probe runs without first refreshing the view,
    /// so it reads the entered permanent's characteristics from before it was
    /// on the battlefield (CR 603.6b).
    AfterWriteStaleView,
    /// A created prevention shield's source clause no longer rechecks the
    /// source's subtype when the damage would be dealt (CR 609.7b, 615.9).
    ShieldSubtypeNotRechecked,
    /// A compiled card's delayed trigger that follows one object triggers on
    /// any object's event (CR 603.7c).
    DelayedNamedIgnored,
    /// A compiled card's delayed trigger "this turn" never ends (CR 603.7b).
    DelayedThisTurnLasts,
    /// A compiled card's delayed trigger "until your next turn" never ends as that
    /// turn begins (CR 611.2a).
    DelayedUntilTurnLasts,
    /// One "until the end of your next turn" ends with the turn it is made in (wrong, CR 611.2a).
    DelayedNextEndIsThisTurns,
    /// One "until the end of your next turn" ends as that turn begins (wrong, CR 514.2).
    DelayedNextEndIsItsBeginning,
    /// A discard's madness replacement exiles the card but does not mark it,
    /// so no madness trigger pends (CR 702.35a).
    MadnessNotMarked,
    /// A madness trigger whose card is not cast leaves it in exile (CR
    /// 702.35a).
    MadnessDeclineStays,
    /// A madness trigger's cast locks the card's mana cost, not its madness
    /// cost (CR 702.35b).
    MadnessPaysManaCost,
    /// A spell cast for its madness cost is exiled as it leaves the stack, as
    /// a flashback spell is (CR 702.35c).
    MadnessSpellExiled,
    /// A spell cast for its madness cost does not designate `facts::ALT`, so
    /// a `Cond::AltCostPaid` branch takes the unpaid arm (CR 702.35b, 118.9).
    MadnessBranchUnpaid,
    /// A madness cast ignores `{X}` in the madness cost, so X is never
    /// announced and reads 0 (CR 702.35b, 107.3a).
    MadnessXUnannounced,
    /// Every card with miracle that a player draws asks, not only the first card
    /// drawn in the turn (CR 702.94a).
    MiracleOnAnyDraw,
    /// Where one draw is replaced by several, a miracle card asks only after the
    /// last of them (CR 121.2, 702.94a).
    MiracleAskedAfterEveryDraw,
    /// A card revealed for miracle puts no trigger on the stack (CR 702.94a).
    MiracleRevealWithoutTrigger,
    /// A card in a hand that was given miracle asks nothing as it is drawn (wrong, CR 113.10, 702.94a).
    GivenMiracleAsksNothing,
    /// Only the top card of a permanent is checked for giving miracle, missing lower cards of a merged permanent (wrong, CR 702.140e, 702.94a).
    GivenMiracleTopCardOnly,
    /// A card with miracle asks for one of them and not for each (wrong, CR 113.2c, 702.94a).
    OneMiracleAsks,
    /// The second of two miracles that a card was given by the same ability asks again after each answer (wrong, CR
    /// 113.2c, 702.94a).
    SameMiracleAsksWithoutEnd,
    /// Of the miracles a card was given for one cost, one asks (wrong, CR 113.2c, 702.94a).
    MiraclesOfOneCostAskOnce,
    /// A card cast for the miracle it was given costs its mana cost (wrong, CR 118.9).
    GivenMiraclePaysTheManaCost,
    /// A card in a hand can't be cycled for a cost it was given (wrong, CR 113.10, 702.29a).
    GivenCyclingNotOffered,
    /// A card that was given cycling is no card with cycling (wrong, CR 113.10, 702.29b).
    GivenCyclingNotHad,
    /// A leaves-the-battlefield trigger of its own source carries no count of
    /// the +1/+1 counters the source had as it last existed: it reads 0
    /// (CR 603.10a, 702.43a).
    DiesCountersReadZero,
    /// A delayed trigger made by an ability is controlled by the active
    /// player, not by the controller of the ability that made it (CR 603.7e).
    DelayedControllerActive,
    /// A delayed trigger that follows one object reads a damage event as naming
    /// no object, so it never hears that object's damage (CR 603.7c, 510.2).
    DelayedDamageNamesNone,
    /// A delayed trigger that follows the source of damage waits for damage dealt
    /// to that object instead (CR 603.7c, 510.2).
    DelayedDamageFollowsDamaged,
    /// The context holds no seat for an earlier target that is a player, so a
    /// target filter on "that player's graveyard" matches no card (wrong,
    /// CR 108.3, 701.24a).
    TargetOwnerUnread,
    /// The same, for a filter on "permanents that player controls": the
    /// chosen player's seat is unread, so none is theirs (wrong, CR 608.2c, 115.1).
    TargetControllerUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AfterWriteStaleView, "after-write-stale-view"),
    (M::ShieldSubtypeNotRechecked, "shield-subtype-not-rechecked"),
    (M::DelayedNamedIgnored, "delayed-named-ignored"),
    (M::DelayedThisTurnLasts, "delayed-this-turn-lasts"),
    (M::DelayedUntilTurnLasts, "delayed-until-turn-lasts"),
    (M::DelayedNextEndIsThisTurns, "delayed-next-end-is-this-turns"),
    (M::DelayedNextEndIsItsBeginning, "delayed-next-end-is-its-beginning"),
    (M::MadnessNotMarked, "madness-not-marked"),
    (M::MadnessDeclineStays, "madness-decline-stays"),
    (M::MadnessPaysManaCost, "madness-pays-mana-cost"),
    (M::MadnessSpellExiled, "madness-spell-exiled"),
    (M::MadnessBranchUnpaid, "madness-branch-unpaid"),
    (M::MadnessXUnannounced, "madness-x-unannounced"),
    (M::MiracleOnAnyDraw, "miracle-on-any-draw"),
    (
        M::MiracleAskedAfterEveryDraw,
        "miracle-asked-after-every-draw",
    ),
    (
        M::MiracleRevealWithoutTrigger,
        "miracle-reveal-without-trigger",
    ),
    (M::GivenMiracleAsksNothing, "given-miracle-asks-nothing"),
    (M::GivenMiracleTopCardOnly, "given-miracle-top-card-only"),
    (M::OneMiracleAsks, "one-miracle-asks"),
    (
        M::SameMiracleAsksWithoutEnd,
        "same-miracle-asks-without-end",
    ),
    (M::MiraclesOfOneCostAskOnce, "miracles-of-one-cost-ask-once"),
    (
        M::GivenMiraclePaysTheManaCost,
        "given-miracle-pays-the-mana-cost",
    ),
    (M::GivenCyclingNotOffered, "given-hand-ability-not-offered"),
    (M::GivenCyclingNotHad, "given-cycling-is-not-had"),
    (M::DiesCountersReadZero, "dies-counters-read-zero"),
    (M::DelayedControllerActive, "delayed-controller-active"),
    (M::DelayedDamageNamesNone, "delayed-damage-names-none"),
    (M::DelayedDamageFollowsDamaged, "delayed-damage-follows-the-damaged"),
    (M::TargetOwnerUnread, "target-owner-unread"),
    (M::TargetControllerUnread, "target-controller-unread"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AfterWriteStaleView,
        &["603.6b", "611.3c"],
        &["an-enters-trigger-sees-the-types-a-static-gives-as-it-enters"],
    ),
    (
        M::ShieldSubtypeNotRechecked,
        &["609.7b", "615.9"],
        &["a-prevention-shield-rechecks-the-source-when-damage-is-dealt"],
    ),
    (
        M::DelayedNamedIgnored,
        &["601.2c"],
        &["a-real-spells-delayed-trigger-follows-only-its-target"],
    ),
    (
        M::DelayedThisTurnLasts,
        &["601.2c"],
        &["a-real-spells-delayed-trigger-ends-with-the-turn"],
    ),
    (
        M::DelayedUntilTurnLasts,
        &["500.12"],
        &["a-real-sorcerys-until-your-next-turn-trigger-ends-as-that-turn-begins"],
    ),
    (
        M::DelayedNextEndIsThisTurns,
        &["603.7d"],
        &["a-real-trigger-until-the-end-of-your-next-turn-hears-spells-through-that-turn"],
    ),
    (
        M::DelayedNextEndIsItsBeginning,
        &["603.7d"],
        &["a-real-trigger-until-the-end-of-your-next-turn-hears-spells-through-that-turn"],
    ),
    (
        M::MadnessNotMarked,
        &["702.35", "702.35a"],
        &[
            "a-real-madness-card-is-cast-for-its-madness-cost",
            "a-real-madness-card-not-cast-goes-to-the-graveyard",
        ],
    ),
    (
        M::MadnessDeclineStays,
        &["702.35a"],
        &["a-real-madness-card-not-cast-goes-to-the-graveyard"],
    ),
    (
        M::MadnessPaysManaCost,
        &["702.35b"],
        &["a-real-madness-card-is-cast-for-its-madness-cost"],
    ),
    (
        M::MadnessSpellExiled,
        &["702.35c"],
        &["a-real-madness-spell-resolves-into-the-graveyard"],
    ),
    (
        M::MadnessBranchUnpaid,
        &["702.35b"],
        &[
            "a-real-madness-branch-spell-uses-announced-x-when-cast-for-madness",
            "a-real-madness-branch-control-spell-checks-toughness-against-x",
        ],
    ),
    (
        M::MiracleOnAnyDraw,
        &["702.94", "702.94a", "607.2d"],
        &[
            "a-real-miracle-card-drawn-second-in-the-turn-asks-nothing",
            "a-real-creature-card-drawn-first-in-a-turn-is-shown-and-draws-a-card",
            "a-real-basic-land-drawn-first-in-a-turn-draws-a-card-and-no-other-land-does",
            "a-real-judge-lets-its-player-show-the-first-card-of-any-turn",
        ],
    ),
    (
        M::MiracleAskedAfterEveryDraw,
        &["702.94a", "607.2d"],
        &[
            "a-real-miracle-question-stands-between-the-two-draws-a-replacement-made",
            "a-real-judge-asks-between-the-two-draws-that-one-was-replaced-by",
        ],
    ),
    (
        M::GivenMiracleAsksNothing,
        &["702.94a"],
        &[
            "a-real-dragon-gives-a-sorcery-card-miracle-on-another-players-turn",
            "a-real-given-miracle-is-asked-about-before-the-second-draw-that-replaced-one",
        ],
    ),
    (
        M::GivenMiracleTopCardOnly,
        &["702.140e", "702.94a"],
        &[
            "a-real-merged-permanent-whose-lower-card-gives-miracle-asks",
            "a-real-copy-of-a-merged-miracle-giver-asks-after-the-original-dies",
            "two-real-merged-permanents-with-lower-miracle-givers-each-ask",
        ],
    ),
    (
        M::OneMiracleAsks,
        &["702.94a"],
        &[
            "a-real-card-with-miracle-is-offered-for-its-own-cost-and-for-the-one-it-was-given",
            "two-real-givers-of-miracle-at-two-costs-each-ask-and-a-copy-of-one-asks-no-more",
        ],
    ),
    (
        M::SameMiracleAsksWithoutEnd,
        &["113.2c"],
        &[
            "a-real-miracle-given-twice-by-the-same-card-is-declined-for-each",
            "a-real-miracle-given-twice-by-the-same-card-is-cast-once",
        ],
    ),
    (
        M::MiraclesOfOneCostAskOnce,
        &["113.2c"],
        &[
            "a-real-miracle-given-twice-is-cast-though-the-first-trigger-is-countered",
            "a-real-miracle-of-the-same-card-is-asked-about-after-the-giver-of-the-one-before-left",
            "a-real-miracle-given-twice-by-the-same-card-is-cast-once",
            "a-real-miracle-given-twice-by-the-same-card-is-declined-for-each",
        ],
    ),
    (
        M::GivenMiraclePaysTheManaCost,
        &["702.94a"],
        &["a-real-given-miracle-is-cast-for-its-cost-after-its-giver-has-left"],
    ),
    (
        M::GivenCyclingNotOffered,
        &["702.29a"],
        &["a-real-land-card-in-the-hand-is-cycled-for-the-cost-it-was-given"],
    ),
    (
        M::GivenCyclingNotHad,
        &["702.29a"],
        &["a-real-card-that-was-given-cycling-is-a-card-with-cycling-as-it-is-discarded"],
    ),
    (
        M::MiracleRevealWithoutTrigger,
        &["702.94", "702.94a"],
        &["a-real-miracle-card-drawn-in-the-draw-step-is-cast-from-its-trigger"],
    ),
    (
        M::MadnessXUnannounced,
        &["702.35b"],
        &["a-real-madness-branch-spell-uses-announced-x-when-cast-for-madness"],
    ),
    (
        M::DiesCountersReadZero,
        &["702.43a"],
        &["a-real-modular-creature-moves-its-counters-when-it-dies"],
    ),
    (
        M::DelayedControllerActive,
        &["603.7e"],
        &["a-delayed-trigger-of-another-seats-ability-pays-that-seat"],
    ),
    (
        M::DelayedDamageNamesNone,
        &["603.7c"],
        &[
            "a-real-this-turn-trigger-draws-for-the-chosen-creatures-combat-damage",
            "a-real-this-turn-trigger-draws-for-damage-to-a-planeswalker",
        ],
    ),
    (
        M::DelayedDamageFollowsDamaged,
        &["603.7c"],
        &[
            "a-real-this-turn-trigger-draws-for-damage-to-a-planeswalker",
            "a-real-this-turn-trigger-destroys-what-the-chosen-creature-hit",
            "a-real-this-turn-trigger-destroys-a-creature-hit-by-first-strike",
            "a-real-this-turn-trigger-is-silent-for-damage-to-the-chosen-creature",
            "a-real-instants-chosen-creature-deals-on-what-it-is-dealt-not-what-it-deals",
            "a-real-instants-chosen-creature-deals-on-all-that-two-blockers-deal-it-at-once",
            "a-real-instant-gains-life-for-an-attackers-damage-to-the-chosen-creature-alone",
        ],
    ),
    (
        M::TargetOwnerUnread,
        &["701.24a"],
        &["a-real-enter-trigger-shuffles-the-chosen-players-graveyard-cards-in"],
    ),
    (
        M::TargetControllerUnread,
        &["109.1"],
        &["a-real-spell-destroys-a-land-the-chosen-opponent-controls"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AfterWriteStaleView, "gx-core::trigger"),
    (M::ShieldSubtypeNotRechecked, "gx-core::replace"),
    (M::DelayedNamedIgnored, "gx-core::trigger"),
    (M::DelayedThisTurnLasts, "gx-core::exec::delay"),
    (M::DelayedUntilTurnLasts, "gx-core::control::trigger"),
    (M::DelayedNextEndIsThisTurns, "gx-core::control::trigger"),
    (M::DelayedNextEndIsItsBeginning, "gx-core::control::trigger"),
    (M::MadnessNotMarked, "gx-core::replace::rider"),
    (M::MadnessDeclineStays, "gx-core::trigger::madness"),
    (M::MadnessPaysManaCost, "gx-core::control::cast::origin::madness"),
    (M::MadnessSpellExiled, "gx-core::control::cast::origin"),
    (
        M::MadnessBranchUnpaid,
        "gx-core::control::cast::origin::alt_ask",
    ),
    (
        M::MadnessXUnannounced,
        "gx-core::control::cast::origin::madness",
    ),
    (M::MiracleOnAnyDraw, "gx-core::trigger::miracle"),
    (
        M::MiracleAskedAfterEveryDraw,
        "gx-core::trigger::miracle",
    ),
    (
        M::MiracleRevealWithoutTrigger,
        "gx-core::control::choose::miracle",
    ),
    (M::GivenMiracleAsksNothing, "gx-core::trigger::miracle"),
    (M::GivenMiracleTopCardOnly, "gx-core::trigger::miracle"),
    (M::OneMiracleAsks, "gx-core::trigger::miracle"),
    (M::SameMiracleAsksWithoutEnd, "gx-core::trigger::miracle"),
    (M::MiraclesOfOneCostAskOnce, "gx-core::trigger::miracle"),
    (M::GivenCyclingNotOffered, "gx-core::control::activate::hand"),
    (M::GivenCyclingNotHad, "gx-view::chars::abilities"),
    (
        M::GivenMiraclePaysTheManaCost,
        "gx-core::control::cast::origin::madness",
    ),
    (M::DiesCountersReadZero, "gx-core::trigger"),
    (M::DelayedControllerActive, "gx-core::exec::delay"),
    (M::DelayedDamageNamesNone, "gx-core::trigger"),
    (M::DelayedDamageFollowsDamaged, "gx-core::trigger"),
    (M::TargetOwnerUnread, "gx-core::filter_cx::targets"),
    (M::TargetControllerUnread, "gx-core::filter_cx::targets"),
];
