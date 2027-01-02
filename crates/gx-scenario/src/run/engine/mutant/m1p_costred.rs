//! `gx-scenario::run::engine::mutant::m1p_costred`: the wrong engines of the
//! M1P-13b lane, of M1DB-3 and of a spell payable only by its alternative
//! cost (CR 601.2a, 601.2b, 601.2f, 118.7, 118.9). Each is an engine
//! point: a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`, turned on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build
//! only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a `HOMES` row
//! and the `on(..)` call site.

use super::hooks::Hooks;

group! {
    M1pCostred;
    /// A conditional reduction ("costs {1} less if you control a Wizard")
    /// applies whether its condition holds or not (CR 601.2f). Engine point
    /// `cost-condition-ignored`.
    CostConditionIgnored,
    /// The listing tests only the mana cost, never the alternative cost
    /// (CR 118.9). Engine point `alt-cost-not-listed`.
    AltCostNotListed,
    /// The cast asks which cost to pay when the mana cost cannot be paid
    /// (CR 601.2b). Engine point `alt-printed-offered-unpayable`.
    AltPrintedOfferedUnpayable,
    /// Whether the mana cost can be paid is asked of one walk of the sources, and
    /// a listed cast is sent to an alternative cost nothing can pay (CR 601.2b,
    /// 601.2h). Engine point `alt-asked-by-one-walk`.
    AltAskedByOneWalk,
    /// Whether the mana way of a required cost can be paid is asked of one walk of
    /// the sources, so a way the caster can pay is not offered (CR 601.2b, 601.2g).
    /// Engine point `cost-choice-asked-by-one-walk`.
    CostChoiceAskedByOneWalk,
    /// Whether a kicker can be paid is asked of one walk of the sources, so one the
    /// caster can pay is not offered (CR 601.2b, 601.2g).
    /// Engine point `kicker-asked-by-one-walk`.
    KickerAskedByOneWalk,
    /// How often a multikicker can be paid is asked of one walk of the sources, so
    /// the last time the caster can pay is not offered (CR 601.2b, 601.2g).
    /// Engine point `multikicker-asked-by-one-walk`.
    MultikickerAskedByOneWalk,
    /// Whether one more mode with a cost can be paid is asked of one walk of the
    /// sources, so one the caster can pay is not offered (CR 601.2b, 601.2g).
    /// Engine point `mode-cost-asked-by-one-walk`.
    ModeCostAskedByOneWalk,
    /// The cast asks which cost to pay when only the mana cost can be paid
    /// (CR 601.2b, 601.2f). Engine point `alt-offered-unpayable`.
    AltOfferedUnpayable,
    /// An alternative cost under a battlefield count is offered whether the
    /// count holds or not (CR 118.9). Engine point `alt-cost-condition-ignored`.
    AltCostConditionIgnored,
    /// The listing counts a tap of the alternative cost that leaves its mana
    /// unpayable (CR 601.2b). Engine point `alt-listing-tap-ignores-mana`.
    AltListingTapIgnoresMana,
    /// A second copy in hand is listed for what the first one's alternative
    /// cost comes to (CR 118.9, 601.2f). Engine point `other-ways-answer-kept`.
    OtherWaysAnswerKept,
    /// A cast that needed its card's own flash-for permission skips the
    /// surcharge (CR 601.3c). Engine point `flash-for-surcharge-unpaid`.
    FlashForSurchargeUnpaid,
    /// A cast that needed its card's own flash permission does not pay the part of its cost that is no mana (CR
    /// 601.3c, 601.2h). Engine point `flash-for-part-unpaid`.
    FlashForPartUnpaid,
    /// A card is listed by its own flash permission though the part of its cost that is no mana can't be paid (CR
    /// 601.3c, 118.3). Engine point `flash-for-part-unasked`.
    FlashForPartUnasked,
    /// A reduction read from the spell's target applies whatever target was
    /// chosen (CR 601.2f). Engine point `targets-match-ignored`.
    TargetsMatchIgnored,
    /// The listing looks for the target that makes a spell cheaper among the permanents alone, not at a
    /// spell or a card (CR 601.2c). Engine point `targets-match-looks-at-permanents`.
    TargetsMatchLooksAtPermanents,
    /// The listing counts an object that the spell can't target (CR 601.2c). Engine point
    /// `targets-match-counts-no-target`.
    TargetsMatchCountsNoTarget,
    /// The target decision offers every legal target of a spell reduced by its
    /// target, though one leaves the total unpayable (CR 601.2c, 601.2h).
    /// Engine point `target-stage-ignores-cost-route`.
    TargetStageIgnoresCostRoute,
    /// The target decision of a cast with X, an alternative cost or a
    /// commander tax offers every legal target, as a plain cast's list does
    /// (CR 601.2c, 601.2h). Engine point `target-stage-framed-ignores-route`.
    TargetStageFramedIgnoresRoute,
    /// A cast from the graveyard by a card's own permission reads only the
    /// sorcery-timing window, never a flash permission (CR 601.3e, 702.8a).
    /// Engine point `flashback-ignores-flash-permission`.
    FlashbackIgnoresFlashPermission,
    /// A reduction counting the permanents that pass a filter ("for each
    /// attacking creature") counts every permanent
    /// (CR 601.2f, 118.7a). Engine point `filtered-count-ignores-filter`.
    FilteredCountIgnoresFilter,
    /// A spell whose every mode has a cost of its own is listed with the
    /// printed cost alone, though no mode can be paid (CR 601.3, 700.2h,
    /// 702.172a). Engine point `spree-listed-unpayable`.
    SpreeListedUnpayable,
    /// The listing of a commander's spell whose modes cost extra leaves out the
    /// commander's tax (CR 903.8, 700.2h, 601.2f). Engine point
    /// `mode-listing-no-tax`.
    ModeListingNoTax,
    /// A cast from exile under a permission is listed with the printed cost
    /// alone, though no costly mode can be paid (CR 601.3, 700.2h, 702.172a).
    /// Engine point `origin-mode-cost-unchecked`.
    OriginModeCostUnchecked,
    /// Undaunted counts an opponent who has left the game (CR 702.125b).
    /// Engine point `undaunted-counts-departed`.
    UndauntedCountsDeparted,
    /// A reduction for each thing of this turn ("for each other spell cast this
    /// turn") counts the caster's own alone (CR 601.2f). Engine point
    /// `reduction-tally-reads-caster`.
    ReductionTallyReadsCaster,
    /// What a spell's own cost counts is counted with its card still in the hand or the graveyard it is
    /// cast from (CR 601.2a, 601.2f). Engine point `cost-counts-the-card-where-it-lies`.
    CostCountsTheCardWhereItLies,
    /// A static reduction counting the permanents that pass a filter ("for each
    /// Ally you control") counts every permanent (CR 601.2f, 118.7a). Engine
    /// point `filtered-cost-count-ignores-filter`.
    FilteredCostCountIgnoresFilter,
    /// Such a reduction finds no counter on any permanent ("for each land you control with a flood
    /// counter on it"; CR 122.1, 601.2f). Engine point `cost-counted-counters-unread`.
    CostCountedCountersUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CostConditionIgnored, "cost-condition-ignored"),
    (M::AltCostNotListed, "alt-cost-not-listed"),
    (M::AltPrintedOfferedUnpayable, "alt-printed-offered-unpayable"),
    (M::AltAskedByOneWalk, "alt-asked-by-one-walk"),
    (M::CostChoiceAskedByOneWalk, "cost-choice-asked-by-one-walk"),
    (M::KickerAskedByOneWalk, "kicker-asked-by-one-walk"),
    (M::MultikickerAskedByOneWalk, "multikicker-asked-by-one-walk"),
    (M::ModeCostAskedByOneWalk, "mode-cost-asked-by-one-walk"),
    (M::AltOfferedUnpayable, "alt-offered-unpayable"),
    (M::AltCostConditionIgnored, "alt-cost-condition-ignored"),
    (M::AltListingTapIgnoresMana, "alt-listing-tap-ignores-mana"),
    (M::OtherWaysAnswerKept, "other-ways-answer-kept"),
    (M::FlashForSurchargeUnpaid, "flash-for-surcharge-unpaid"),
    (M::FlashForPartUnpaid, "flash-for-part-unpaid"),
    (M::FlashForPartUnasked, "flash-for-part-unasked"),
    (M::TargetsMatchIgnored, "targets-match-ignored"),
    (
        M::TargetsMatchLooksAtPermanents,
        "targets-match-looks-at-permanents",
    ),
    (M::TargetsMatchCountsNoTarget, "targets-match-counts-no-target"),
    (M::TargetStageIgnoresCostRoute, "target-stage-ignores-cost-route"),
    (
        M::TargetStageFramedIgnoresRoute,
        "target-stage-framed-ignores-route",
    ),
    (
        M::FlashbackIgnoresFlashPermission,
        "flashback-ignores-flash-permission",
    ),
    (
        M::FilteredCountIgnoresFilter,
        "filtered-count-ignores-filter",
    ),
    (M::SpreeListedUnpayable, "spree-listed-unpayable"),
    (M::ModeListingNoTax, "mode-listing-no-tax"),
    (M::OriginModeCostUnchecked, "origin-mode-cost-unchecked"),
    (M::UndauntedCountsDeparted, "undaunted-counts-departed"),
    (M::ReductionTallyReadsCaster, "reduction-tally-reads-caster"),
    (
        M::CostCountsTheCardWhereItLies,
        "cost-counts-the-card-where-it-lies",
    ),
    (
        M::FilteredCostCountIgnoresFilter,
        "filtered-cost-count-ignores-filter",
    ),
    (M::CostCountedCountersUnread, "cost-counted-counters-unread"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CostConditionIgnored,
        &["601.2f"],
        &[
            "a-spell-costs-less-while-you-control-a-subtype",
            "a-spell-costs-less-while-your-graveyard-holds-enough-cards",
        ],
    ),
    (
        M::AltCostNotListed,
        &["601.2f"],
        &[
            "a-spell-payable-only-by-its-alternative-cost-is-listed",
            "a-conditional-alternative-cost-counts-the-battlefield",
        ],
    ),
    (
        M::KickerAskedByOneWalk,
        &["601.2g"],
        &["a-kicker-is-offered-when-it-can-be-paid"],
    ),
    (
        M::MultikickerAskedByOneWalk,
        &["601.2g"],
        &["a-multikicker-is-offered-as-often-as-it-can-be-paid"],
    ),
    (
        M::ModeCostAskedByOneWalk,
        &["601.2g"],
        &["a-further-mode-with-a-cost-is-offered-when-it-can-be-paid"],
    ),
    (
        M::CostChoiceAskedByOneWalk,
        &["601.2g"],
        &["the-mana-way-of-a-cost-choice-is-offered-when-it-can-be-paid"],
    ),
    (
        M::AltAskedByOneWalk,
        &["601.2g"],
        &["a-listed-cast-is-not-sent-to-an-alternative-cost-nothing-can-pay"],
    ),
    (
        M::AltPrintedOfferedUnpayable,
        &["601.2f"],
        &[
            "a-spell-payable-only-by-its-alternative-cost-is-listed",
            "a-conditional-alternative-cost-counts-the-battlefield",
        ],
    ),
    (
        M::AltOfferedUnpayable,
        &["601.2f"],
        &["the-alternative-cost-is-not-offered-when-it-cannot-be-paid"],
    ),
    (
        M::AltCostConditionIgnored,
        &["601.2f"],
        &[
            "a-conditional-alternative-cost-counts-the-battlefield",
            "a-real-alternative-cost-counts-the-attacking-creatures",
            "a-real-free-alternative-cost-needs-your-own-commander",
        ],
    ),
    (
        M::AltCostConditionIgnored,
        &["702.137a"],
        &["a-real-spectacle-spell-is-offered-only-after-an-opponent-loses-life"],
    ),
    (
        M::AltListingTapIgnoresMana,
        &["601.2f"],
        &[
            "a-spell-payable-only-by-its-alternative-cost-is-listed",
            "a-cost-tapping-three-lands-needs-a-set-that-leaves-the-mana",
        ],
    ),
    (
        M::OtherWaysAnswerKept,
        &["601.2f"],
        &["a-second-copy-is-judged-by-its-own-alternative-cost"],
    ),
    (
        M::FlashForSurchargeUnpaid,
        &["601.3c"],
        &["a-flash-permission-for-more-is-paid-only-when-used"],
    ),
    (
        M::FlashForPartUnpaid,
        &["601.3c"],
        &["a-real-spell-has-flash-for-a-beheld-dragon"],
    ),
    (
        M::FlashForPartUnasked,
        &["601.3c"],
        &["a-real-spell-has-no-flash-with-nothing-to-behold"],
    ),
    (
        M::TargetsMatchIgnored,
        &["601.2f"],
        &["a-real-spell-is-paid-in-full-for-the-untapped-creature-it-targets"],
    ),
    (
        M::TargetStageIgnoresCostRoute,
        &["601.2c", "601.2f"],
        &[
            "a-target-stage-offers-only-targets-that-keep-the-cast-payable",
            "a-real-denial-costs-less-for-a-blue-spell-alone",
            "a-real-refusal-takes-coloured-mana-off-for-an-instant",
            "a-real-scatter-costs-less-for-a-creature-spell",
            "a-real-vow-costs-less-for-a-small-creature-card",
            "a-real-rite-costs-less-for-a-small-creature-card",
        ],
    ),
    (
        M::TargetsMatchLooksAtPermanents,
        &["601.2f"],
        &[
            "a-real-denial-costs-less-for-a-blue-spell-alone",
            "a-real-refusal-takes-coloured-mana-off-for-an-instant",
            "a-real-scatter-costs-less-for-a-creature-spell",
            "a-real-vow-costs-less-for-a-small-creature-card",
            "a-real-rite-costs-less-for-a-small-creature-card",
        ],
    ),
    (
        M::TargetsMatchCountsNoTarget,
        &["601.2f"],
        &[
            "a-real-vow-pays-in-full-for-a-large-creature-card",
            "a-real-rite-pays-in-full-for-a-large-creature-card",
        ],
    ),
    (
        M::TargetStageFramedIgnoresRoute,
        &["601.2c"],
        &[
            "a-target-stage-keeps-cost-route-targets-for-a-cast-with-x",
            "a-target-stage-keeps-cost-route-targets-for-an-alternative-cost",
            "a-target-stage-keeps-cost-route-targets-for-a-commander-tax",
            "a-target-stage-keeps-cost-route-targets-for-a-cast-without-paying",
            "a-target-stage-keeps-cost-route-targets-for-a-flashback-cast",
        ],
    ),
    (
        M::FlashbackIgnoresFlashPermission,
        &["601.3e"],
        &["a-flash-permission-reaches-a-flashback-cast"],
    ),
    (
        M::FilteredCountIgnoresFilter,
        &["601.2f"],
        &[
            "a-real-spell-costs-less-for-each-attacking-creature",
        ],
    ),
    (
        M::SpreeListedUnpayable,
        &["702.172a"],
        &["a-spell-whose-every-mode-costs-more-is-listed-only-if-one-can-be-paid"],
    ),
    (
        M::SpreeListedUnpayable,
        &["702.172"],
        &["a-real-spree-spell-is-not-castable-when-no-mode-can-be-paid"],
    ),
    (
        M::ModeListingNoTax,
        &["903.8"],
        &["a-commander-with-costly-modes-is-not-listed-when-the-tax-cannot-be-paid"],
    ),
    (
        M::OriginModeCostUnchecked,
        &["702.172a"],
        &["a-spell-with-costly-modes-cast-from-exile-needs-one-payable-mode"],
    ),
    (
        M::UndauntedCountsDeparted,
        &["702.125b"],
        &["a-real-undaunted-spell-does-not-count-an-opponent-who-left"],
    ),
    (
        M::ReductionTallyReadsCaster,
        &["601.2f"],
        &[
            "a-cost-that-counts-the-spells-of-a-turn-counts-those-of-every-player",
            "a-real-spell-costs-less-for-opponents-casts-and-scries-705cc928",
        ],
    ),
    (
        M::CostCountsTheCardWhereItLies,
        &["601.2f"],
        &[
            "a-graveyard-count-reduction-cast-from-the-graveyard-skips-itself",
            "a-borrowed-creature-counts-the-hand-of-the-player-its-owner-chose-once-the-spell-has-left-it",
            "a-size-counts-the-cards-in-exile-once-the-spell-cast-from-there-has-left-it",
            "a-size-made-of-an-exiled-cards-size-is-read-once-the-spell-has-left-the-hand",
            "a-count-of-creatures-by-power-is-read-once-the-spell-has-left-the-hand",
            "a-size-that-counts-the-hand-is-read-once-the-spell-has-left-it",
            "a-total-of-toughness-that-counts-the-cards-in-hand-is-read-once-the-card-is-on-the-stack",
        ],
    ),
    (
        M::FilteredCostCountIgnoresFilter,
        &["601.2f"],
        &["a-real-static-reduction-counts-the-allies-you-control"],
    ),
    (
        M::CostCountedCountersUnread,
        &["601.2f"],
        &[
            "a-real-sea-takes-blue-and-then-generic-mana-off-the-first-sorcery",
            "a-real-sea-takes-generic-mana-off-a-first-sorcery-without-blue",
            "a-real-guardian-counts-creatures-with-counters-for-itself-and-for-others",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CostConditionIgnored, "gx-core::control::cast::affinity"),
    (M::AltCostNotListed, "gx-core::control::cast::origin"),
    (M::AltPrintedOfferedUnpayable, "gx-core::control::cast::origin"),
    (M::AltAskedByOneWalk, "gx-core::control::cast::kick"),
    (M::KickerAskedByOneWalk, "gx-core::control::cast::kick"),
    (M::MultikickerAskedByOneWalk, "gx-core::control::cast::kick"),
    (M::ModeCostAskedByOneWalk, "gx-core::control::cast::modes::several"),
    (
        M::CostChoiceAskedByOneWalk,
        "gx-core::control::cast::required_cost",
    ),
    (M::AltOfferedUnpayable, "gx-core::control::cast::origin"),
    (M::AltCostConditionIgnored, "gx-core::control::cast::affinity"),
    (M::AltListingTapIgnoresMana, "gx-core::control::cast::origin"),
    (M::OtherWaysAnswerKept, "gx-core::control::cast::costmods"),
    (
        M::FlashForSurchargeUnpaid,
        "gx-core::control::cast::flash_for",
    ),
    (M::FlashForPartUnpaid, "gx-core::control::cast::flash_for"),
    (M::FlashForPartUnasked, "gx-core::control::cast::flash_for"),
    (
        M::TargetsMatchIgnored,
        "gx-core::control::cast::origin::target_match",
    ),
    (
        M::TargetsMatchLooksAtPermanents,
        "gx-core::control::cast::origin::target_match",
    ),
    (
        M::TargetsMatchCountsNoTarget,
        "gx-core::control::cast::origin::target_match",
    ),
    (
        M::TargetStageIgnoresCostRoute,
        "gx-core::control::cast::target_pay",
    ),
    (
        M::TargetStageFramedIgnoresRoute,
        "gx-core::control::cast::target_pay",
    ),
    (
        M::FlashbackIgnoresFlashPermission,
        "gx-core::control::cast::origin",
    ),
    (M::FilteredCountIgnoresFilter, "gx-core::control::cast::affinity"),
    (M::SpreeListedUnpayable, "gx-core::control::cast::mode_cost"),
    (M::ModeListingNoTax, "gx-core::control::cast::mode_cost"),
    (M::OriginModeCostUnchecked, "gx-core::control::cast::origin"),
    (M::UndauntedCountsDeparted, "gx-core::exec::each::seat_from"),
    (M::ReductionTallyReadsCaster, "gx-core::control::cast::affinity"),
    (
        M::CostCountsTheCardWhereItLies,
        "gx-core::control::cast::affinity",
    ),
    (
        M::FilteredCostCountIgnoresFilter,
        "gx-core::control::cast::costmods",
    ),
    (M::CostCountedCountersUnread, "gx-core::control::cast::costmods"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
