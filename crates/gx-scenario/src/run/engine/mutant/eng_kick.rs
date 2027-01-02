//! `gx-scenario::run::engine::mutant::eng_kick`: engine points for an optional
//! cost with a part that is no mana (CR 702.33a, 118.3, 601.2h). A variant is
//! a one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build
//! only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a `HOMES` row
//! and the `on(..)` call site.

group! {
    EngKick;
    /// `payable` offers the kick without testing that the caster controls
    /// enough permanents to sacrifice for it (CR 702.33a, 601.2b, 118.3).
    KickSacrificeUnchecked,
    /// The part and the mana of an optional cost are asked about apart, so one permanent serves as both (CR
    /// 118.3, 702.166a). Engine point `chosen-part-asked-apart` in `gx-core::control::cast::required_cost`.
    ChosenPartAskedApart,
    /// The search does not know of the creature that a part puts counters on, or of the card or permanent
    /// that it shows, and gives it up for mana (CR 701.4a, 701.68a). Engine point
    /// `search-forgets-what-a-part-shows` in `gx-core::control::question::packed`.
    SearchForgetsWhatAPartShows,
    /// The search does not tap a creature for mana to untap it for the cost (CR 601.2g, 602.2b). Engine point
    /// `search-taps-nothing-for-an-untap-cost` in `gx-core::control::question::packed`.
    SearchTapsNothingForAnUntapCost,
    /// A special action, "unless you pay" and "you may pay" are asked about with the mana that is counted alone, not with
    /// the search (CR 601.2g, 605.3a). Engine point `cost-made-asks-the-count-alone` in
    /// `gx-core::control::activate::cost_only`.
    CostMadeAsksTheCountAlone,
    /// An effect that lets a card be cast with mana of any type leaves its mana as it is (CR 609.4b). Engine point
    /// `effect-leave-to-spend-forgotten` in `gx-core::control::cast::origin::top_permit::any_type`.
    EffectLeaveToSpendForgotten,
    /// The search does not know of what a part takes for a total, creatures by their power or cards of the
    /// graveyard by their mana value, and uses it for mana (CR 118.3, 701.59b, 702.194a). Engine point
    /// `search-forgets-a-part-by-total` in `gx-core::control::question::packed`.
    SearchForgetsAPartByTotal,
    /// The search does not know of the counters that a play's own cost removes from its source, and uses them for
    /// mana too (CR 118.3, 601.2h). Engine point `search-forgets-its-own-counters` in
    /// `gx-core::control::question::packed`.
    SearchForgetsItsOwnCounters,
    /// A creature with a power of 0 takes a place in the question about a part paid by power, which has room for
    /// 32 objects (CR 107.1b, 702.194a). Engine point `a-creature-without-power-takes-room` in
    /// `gx-core::control::activate::costs::power`.
    PowerlessCreatureTakesRoom,
    /// Any objects pay a part that asks for objects with different names, for two of one name or for cards of a
    /// single graveyard (CR 118.3, 201.2a, 201.2b). Engine point `cost-group-ignored` in
    /// `gx-core::control::choose::rule`.
    CostGroupIgnored,
    /// The search does not know that a card which a mana ability puts into the graveyard is one of so many cards of a
    /// single graveyard (CR 601.2g, 601.2h). Engine point `cost-group-of-the-graveyard-is-of-now` in
    /// `gx-core::control::question::packed`.
    CostGroupOfNow,
    /// A pool with the mana pays the whole cost, though a mana ability still has to bring the life or the card
    /// that another part takes (CR 118.3, 601.2g). Engine point `pool-with-the-mana-pays-all` in
    /// `gx-core::control::pay`.
    ManaInThePoolPaysAll,
    /// The card of a permanent that a mana ability gave up still pays the part that exiles that permanent (CR 118.3,
    /// 400.7). Engine point `card-given-up-pays-as-the-source` in `gx-core::control::activate::question`.
    CardGivenUpPaysAsTheSource,
    /// A cost takes a creature that is large enough before its mana is made, however small it is then (CR 208.1,
    /// 601.2h). Engine point `cost-measures-sizes-of-now` in `gx-core::control::question::steady`.
    CostMeasuresSizesOfNow,
    /// How mana may be spent is locked with the total, whatever leaves to pay it (CR 609.4b). Engine point
    /// `mana-spending-locked-with-the-total` in `gx-core::control::cast::total`.
    SpendingLocked,
    /// What a mana ability may give up is told by the records alone, where an effect ends too (CR 601.2g, 118.3).
    /// Engine point `mana-pick-asks-the-records-alone` in `gx-core::control::question`.
    ManaPickOfRecords,
    /// The window takes the mana of the plain sources for made before the ability it lists, which can turn one of them
    /// off (CR 601.2g). Engine point `pay-window-step-taken-after-the-lands` in `gx-core::payment::search`.
    StepTakenAfterTheLands,
    /// No count of the permanents a player controls misses what is given up for mana (CR 601.2g, 611.3a). Engine
    /// point `pay-window-count-ends-unseen` in `gx-core::control::question::steady`.
    CountEndsUnseen,
    /// A card that another part of the same cost puts into the graveyard never pays for delve (CR 601.2h, 702.66a).
    /// Engine point `delve-before-the-other-costs` in `gx-core::payment::table`.
    DelveBeforeTheOtherCosts,
    /// A card that an effect exiles instead of a graveyard pays for delve, or for another part that takes cards of the
    /// graveyard (CR 614.1a, 702.66a). Engine point `search-buries-what-is-exiled` in
    /// `gx-core::control::question::packed`.
    SearchBuriesWhatIsExiled,
    /// Teamwork is asked about with the power that the creatures have before the spell's mana is made (CR 601.2g,
    /// 702.194a). Engine point `teamwork-counts-power-of-now` in `gx-core::control::cast::required_cost`.
    TeamworkCountsPowerOfNow,
    /// Two mana abilities whose sources left are taken as begun in either order, whatever used them since (CR
    /// 605.3c). Engine point `mana-abilities-begun-in-any-order` in `gx-core::payment::step`.
    BegunInAnyOrder,
    /// All that the condition of a mana ability looks at is left for the rules code, whose steps run out (CR 605.3b).
    /// Engine point `steps-that-an-open-row-sees-are-open` in `gx-core::control::question::packed`.
    OpenRowOpensAll,
    /// The payment search makes a mana ability again, and searches again what is there after it, where it knows that
    /// neither leads anywhere: its steps run out (CR 605.3b). Engine point `real-board-searched-twice` in
    /// `gx-core::payment::search`.
    RealBoardSearchedTwice,
    /// The payment search goes on after the source of the ability that is paid for was given up for mana, though its
    /// `{T}` is still to be paid: its steps run out (CR 602.2b). Engine point `search-goes-on-without-the-source` in
    /// `gx-core::control::question::packed`.
    SearchGoesOnWithoutTheSource,
    /// A total of power that is too small for a mana ability could grow as permanents are tapped and given up, though
    /// each size that counts them only falls: the payment search runs out of steps (CR 602.5b). Engine point
    /// `total-of-power-short-in-doubt` in `gx-core::control::activate::rows`.
    ShortTotalInDoubt,
    /// Of two creatures without abilities it is all the same which is given up, whatever a mana ability asks of
    /// their power (CR 605.3a). Engine point `open-row-sees-no-difference` in `gx-core::control::question::packed`.
    OpenRowSeesNoDifference,
    /// An alternative cost takes the cards that are in the graveyard before its mana is made (CR 118.9, 601.2g).
    /// Engine point `alternative-cost-takes-what-is-there` in `gx-core::control::cast::origin::alt_cast`.
    AlternativeCostOfNow,
    /// A cost made as something resolves takes the cards that are in the graveyard before its mana is made (CR
    /// 118.12, 601.2g). Engine point `resolving-cost-takes-what-is-there` in
    /// `gx-core::control::activate::cost_only`.
    ResolvingCostOfNow,
    /// The search is not asked about a kicked cast from the hand, or a cast from it as something resolves, where the count
    /// does not find the payment (CR 601.2g, 601.2h). Engine point `hand-cast-price-unasked` in
    /// `gx-core::control::cast::origin`.
    HandCastPriceUnasked,
    /// The search is asked about a kicked cast at the price without the kicker (CR 702.33d, 601.2f). Engine point
    /// `kicked-cast-asked-unkicked` in `gx-core::control::cast::{list_help, twice}`.
    KickedCastAskedUnkicked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::KickSacrificeUnchecked, "kick-sacrifice-unchecked"),
    (M::ChosenPartAskedApart, "chosen-part-asked-apart"),
    (M::SearchForgetsWhatAPartShows, "search-forgets-what-a-part-shows"),
    (M::SearchTapsNothingForAnUntapCost, "search-taps-nothing-for-an-untap-cost"),
    (M::CostMadeAsksTheCountAlone, "cost-made-asks-the-count-alone"),
    (M::EffectLeaveToSpendForgotten, "effect-leave-to-spend-forgotten"),
    (M::SearchForgetsAPartByTotal, "search-forgets-a-part-by-total"),
    (M::SearchForgetsItsOwnCounters, "search-forgets-its-own-counters"),
    (M::PowerlessCreatureTakesRoom, "a-creature-without-power-takes-room"),
    (M::CostGroupIgnored, "cost-group-ignored"),
    (M::ManaInThePoolPaysAll, "pool-with-the-mana-pays-all"),
    (M::CardGivenUpPaysAsTheSource, "card-given-up-pays-as-the-source"),
    (M::CostMeasuresSizesOfNow, "cost-measures-sizes-of-now"),
    (M::SpendingLocked, "mana-spending-locked-with-the-total"),
    (M::ManaPickOfRecords, "mana-pick-asks-the-records-alone"),
    (M::StepTakenAfterTheLands, "pay-window-step-taken-after-the-lands"),
    (M::CountEndsUnseen, "pay-window-count-ends-unseen"),
    (M::DelveBeforeTheOtherCosts, "delve-before-the-other-costs"),
    (M::SearchBuriesWhatIsExiled, "search-buries-what-is-exiled"),
    (M::TeamworkCountsPowerOfNow, "teamwork-counts-power-of-now"),
    (M::BegunInAnyOrder, "mana-abilities-begun-in-any-order"),
    (M::OpenRowOpensAll, "steps-that-an-open-row-sees-are-open"),
    (M::RealBoardSearchedTwice, "real-board-searched-twice"),
    (M::SearchGoesOnWithoutTheSource, "search-goes-on-without-the-source"),
    (M::ShortTotalInDoubt, "total-of-power-short-in-doubt"),
    (M::OpenRowSeesNoDifference, "open-row-sees-no-difference"),
    (M::CostGroupOfNow, "cost-group-of-the-graveyard-is-of-now"),
    (M::AlternativeCostOfNow, "alternative-cost-takes-what-is-there"),
    (M::ResolvingCostOfNow, "resolving-cost-takes-what-is-there"),
    (M::HandCastPriceUnasked, "hand-cast-price-unasked"),
    (M::KickedCastAskedUnkicked, "kicked-cast-asked-unkicked"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ResolvingCostOfNow,
        &["118.3"],
        &["a-creature-given-up-for-mana-is-the-card-that-a-payment-of-a-trigger-exiles"],
    ),
    (
        M::AlternativeCostOfNow,
        &["118.3"],
        &["a-creature-given-up-for-mana-is-the-card-that-an-alternative-cost-exiles"],
    ),
    (
        M::CardGivenUpPaysAsTheSource,
        &["118.3"],
        &["a-real-craft-is-not-paid-with-mana-from-its-own-artifact-given-up"],
    ),
    (
        M::CostMeasuresSizesOfNow,
        &["601.2h"],
        &[
            "a-real-cost-of-a-large-creature-is-not-paid-with-one-that-the-mana-makes-smaller",
            "a-real-cost-of-a-large-creature-is-not-paid-where-the-mana-gives-an-opponent-the-life-that-ends-its-size",
        ],
    ),
    (
        M::SpendingLocked,
        &["609.4b"],
        &[
            "a-real-permission-to-spend-any-mana-ends-as-its-permanent-is-given-up-for-mana",
            "a-real-permission-to-spend-any-mana-is-not-given-up-for-mana-that-needs-it",
        ],
    ),
    (
        M::TeamworkCountsPowerOfNow,
        &["702.194a"],
        &["a-real-creature-that-shrinks-is-given-up-for-the-mana-of-a-teamwork-spell"],
    ),
    (
        M::SearchBuriesWhatIsExiled,
        &["702.66a"],
        &["a-real-land-that-is-exiled-as-it-is-discarded-for-retrace-pays-for-no-delve"],
    ),
    (
        M::DelveBeforeTheOtherCosts,
        &["702.66a"],
        &[
            "a-real-land-discarded-for-retrace-is-exiled-for-delve-of-the-same-spell",
            "a-creature-sacrificed-for-a-spell-is-exiled-for-its-delve",
        ],
    ),
    (
        M::BegunInAnyOrder,
        &["605.3c"],
        &[
            "a-cast-is-not-offered-where-two-mana-abilities-begun-early-would-each-be-inside-the-other",
        ],
    ),
    (
        M::OpenRowOpensAll,
        &["605.3b"],
        &["an-ability-is-not-offered-where-no-order-of-sacrifices-brings-the-total-power-of-a-mana-ability"],
    ),
    (
        M::RealBoardSearchedTwice,
        &["605.3b"],
        &["a-target-is-not-offered-where-no-order-of-three-sacrifices-pays-for-the-spell"],
    ),
    (
        M::SearchGoesOnWithoutTheSource,
        &["602.2b"],
        &["an-x-is-not-offered-where-only-giving-up-the-source-of-the-ability-would-go-on"],
    ),
    (
        M::ShortTotalInDoubt,
        &["605.3b"],
        &["a-target-is-not-offered-where-a-total-of-power-that-counts-what-is-untapped-is-one-short"],
    ),
    (
        M::OpenRowSeesNoDifference,
        &["605.3a"],
        &["a-cast-is-offered-where-the-small-creature-is-given-up-first-for-the-total-power-of-a-mana-ability"],
    ),
    (
        M::CountEndsUnseen,
        &["601.2g"],
        &[
            "a-real-artifact-that-gives-haste-is-offered-for-mana-only-after-the-haste-is-used",
            "a-real-creature-is-given-up-for-mana-only-after-the-haste-that-it-gives-by-its-colours-is-used",
        ],
    ),
    (
        M::StepTakenAfterTheLands,
        &["601.2g"],
        &[
            "a-real-artifact-that-gives-haste-is-offered-for-mana-only-after-the-haste-is-used",
            "a-real-artifact-that-adds-to-a-total-of-power-is-offered-for-mana-only-after-the-total-is-used",
        ],
    ),
    (
        M::ManaPickOfRecords,
        &["118.3"],
        &[
            "a-real-only-source-of-a-colour-is-not-given-up-for-mana-beside-a-lord",
            "a-real-only-source-of-a-colour-is-not-given-up-for-mana-beside-a-conditional-size",
        ],
    ),
    (
        M::ManaInThePoolPaysAll,
        &["118.3"],
        &[
            "a-pool-with-the-mana-waits-for-the-card-that-an-ability-exiles",
            "a-pool-with-the-mana-waits-for-the-life-that-a-mana-ability-brings",
        ],
    ),
    (
        M::ManaInThePoolPaysAll,
        &["601.2g"],
        &["a-real-creature-that-grows-as-its-mana-is-made-is-tapped-for-teamwork"],
    ),
    (
        M::CostGroupOfNow,
        &["118.3"],
        &["a-creature-given-up-for-mana-is-one-of-two-cards-of-a-single-graveyard"],
    ),
    (
        M::KickSacrificeUnchecked,
        &["702.33a", "118.3", "601.2h"],
        &["a-sacrifice-kicker-is-offered-only-with-something-to-sacrifice"],
    ),
    (
        M::ChosenPartAskedApart,
        &["702.166a"],
        &["an-artifact-given-up-for-mana-is-no-bargain-too"],
    ),
    (
        M::SearchTapsNothingForAnUntapCost,
        &["602.2b"],
        &[
            "a-real-creature-tapped-for-mana-is-untapped-as-the-cost",
            "a-real-cost-taps-two-creatures-for-mana-and-untaps-them",
        ],
    ),
    (
        M::SearchForgetsWhatAPartShows,
        &["118.3", "701.4a", "701.68a"],
        &[
            "a-creature-given-up-for-mana-takes-no-blight-counter",
            "a-dragon-given-up-for-mana-is-not-beheld",
            "a-real-card-is-not-discarded-to-foretell-itself-beside-counters-of-a-real-land",
            "a-real-cost-keeps-the-last-tapped-creature-it-untaps",
            "a-real-cost-untaps-no-creature-that-its-own-mana-takes",
        ],
    ),
    (
        M::CostMadeAsksTheCountAlone,
        &["702.37e"],
        &["a-real-creature-turns-up-with-counters-of-a-real-land",],
    ),
    (
        M::CostMadeAsksTheCountAlone,
        &["116.2f"],
        &["a-real-card-is-suspended-with-a-counter-of-a-real-land",],
    ),
    (
        M::CostMadeAsksTheCountAlone,
        &["116.2h"],
        &["a-real-card-is-foretold-with-counters-of-a-real-land",],
    ),
    (
        M::CostMadeAsksTheCountAlone,
        &["116.2k"],
        &["a-real-card-is-plotted-with-counters-of-a-real-land",],
    ),
    (
        M::CostMadeAsksTheCountAlone,
        &["116.2m"],
        &["a-real-door-is-unlocked-with-a-counter-of-a-real-land",],
    ),
    (
        M::CostMadeAsksTheCountAlone,
        &["118.12a"],
        &["a-real-echo-is-paid-with-a-counter-of-a-real-land", "a-real-ward-cost-is-paid-with-counters-of-a-real-land",],
    ),
    (
        M::CostMadeAsksTheCountAlone,
        &["118.12"],
        &["a-real-spell-is-copied-with-counters-of-a-real-land",],
    ),
    (
        M::CostMadeAsksTheCountAlone,
        &["702.24a"],
        &["a-real-cumulative-upkeep-is-paid-with-counters-of-a-real-land",],
    ),
    (
        M::EffectLeaveToSpendForgotten,
        &["609.4b"],
        &["a-real-spell-cast-with-mana-of-any-type-is-paid-through-a-real-artifact", "a-real-spell-cast-with-mana-of-any-type-is-paid-with-a-counter-of-a-real-land",],
    ),
    (
        M::SearchForgetsAPartByTotal,
        &["118.3"],
        &["a-creature-given-up-for-mana-has-no-counters-for-the-cost"],
    ),
    (
        M::SearchForgetsAPartByTotal,
        &["702.194a"],
        &["a-creature-tapped-for-mana-is-not-tapped-for-teamwork"],
    ),
    (
        M::SearchForgetsAPartByTotal,
        &["701.59b"],
        &[
            "a-real-spell-asks-for-no-evidence-that-its-own-mana-takes-22a33139",
            "a-real-spell-asks-for-no-evidence-that-its-own-mana-takes-5e238e67",
            "a-real-spell-asks-for-no-evidence-that-its-own-mana-takes-85ac3efc",
            "a-real-spell-asks-for-no-evidence-that-its-own-mana-takes-96480e86",
            "a-real-spell-asks-for-no-evidence-that-its-own-mana-takes-ec7d550b",
        ],
    ),
    (
        M::SearchForgetsAPartByTotal,
        &["118.3"],
        &[
            "a-real-ability-is-not-offered-where-its-own-mana-takes-the-evidence",
            "the-mana-of-a-real-ability-takes-the-card-that-its-evidence-can-spare",
            "the-mana-of-a-real-creature-spell-takes-the-card-that-its-evidence-can-spare",
        ],
    ),
    (
        M::SearchForgetsItsOwnCounters,
        &["601.2h"],
        &["the-counters-of-a-real-ability-pay-for-its-x-or-for-its-mana"],
    ),
    (
        M::PowerlessCreatureTakesRoom,
        &["702.194a"],
        &["forty-creatures-without-power-pay-for-no-teamwork"],
    ),
    (
        M::CostGroupIgnored,
        &["118.3"],
        &[
            "a-real-discard-of-cards-with-different-names-leaves-out-a-name-already-picked",
            "a-real-discard-of-cards-with-different-names-needs-as-many-names",
        ],
    ),
    (
        M::CostGroupIgnored,
        &["201.2a"],
        &[
            "a-real-discard-of-cards-with-the-same-name-is-not-paid-with-two-names",
            "a-real-discard-of-cards-with-the-same-name-leaves-out-every-other-name",
        ],
    ),
    (
        M::CostGroupIgnored,
        &["118.3"],
        &[
            "a-real-exile-from-a-single-graveyard-is-not-paid-from-two",
            "a-real-exile-from-a-single-graveyard-takes-both-cards-of-one-player",
            "a-real-sacrifice-of-tokens-with-different-names-is-not-paid-with-the-token-that-makes-mana",
            "a-real-sacrifice-of-tokens-with-different-names-spares-the-token-that-makes-mana",
        ],
    ),
    (
        M::HandCastPriceUnasked,
        &["702.33d"],
        &["a-real-kicked-spell-is-paid-with-two-creatures-given-up"],
    ),
    (
        M::HandCastPriceUnasked,
        &["608.2g"],
        &["a-spell-cast-from-the-hand-as-another-resolves-is-paid-with-two-creatures-given-up"],
    ),
    (
        M::KickedCastAskedUnkicked,
        &["601.2f"],
        &["a-real-kicked-spell-is-not-offered-with-one-creature-to-give-up"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AlternativeCostOfNow, "gx-core::control::cast"),
    (M::ResolvingCostOfNow, "gx-core::control::activate"),
    (M::ManaInThePoolPaysAll, "gx-core::control::pay"),
    (M::CardGivenUpPaysAsTheSource, "gx-core::control::activate::question"),
    (M::CostMeasuresSizesOfNow, "gx-core::control::question"),
    (M::SpendingLocked, "gx-core::control::cast"),
    (M::ManaPickOfRecords, "gx-core::control::question"),
    (M::StepTakenAfterTheLands, "gx-core::payment::search"),
    (M::CountEndsUnseen, "gx-core::control::question"),
    (M::DelveBeforeTheOtherCosts, "gx-core::payment::table"),
    (M::SearchBuriesWhatIsExiled, "gx-core::control::question::packed"),
    (M::TeamworkCountsPowerOfNow, "gx-core::control::cast::required_cost"),
    (M::BegunInAnyOrder, "gx-core::payment::step"),
    (M::OpenRowOpensAll, "gx-core::control::question"),
    (M::RealBoardSearchedTwice, "gx-core::payment::search"),
    (M::SearchGoesOnWithoutTheSource, "gx-core::control::question"),
    (M::ShortTotalInDoubt, "gx-core::control::activate"),
    (M::OpenRowSeesNoDifference, "gx-core::control::question"),
    (M::CostGroupOfNow, "gx-core::control::question"),
    (M::KickSacrificeUnchecked, "gx-core::control::cast::kick"),
    (M::ChosenPartAskedApart, "gx-core::control::cast::required_cost"),
    (M::SearchForgetsWhatAPartShows, "gx-core::control::question::packed"),
    (M::SearchTapsNothingForAnUntapCost, "gx-core::control::question::packed"),
    (M::CostMadeAsksTheCountAlone, "gx-core::control::activate::cost_only"),
    (M::EffectLeaveToSpendForgotten, "gx-core::control::cast::origin::top_permit::any_type"),
    (M::SearchForgetsAPartByTotal, "gx-core::control::question::packed"),
    (M::SearchForgetsItsOwnCounters, "gx-core::control::question::packed"),
    (M::PowerlessCreatureTakesRoom, "gx-core::control::activate::costs::power"),
    (M::CostGroupIgnored, "gx-core::control::choose::rule"),
    (M::HandCastPriceUnasked, "gx-core::control::cast::origin"),
    (M::KickedCastAskedUnkicked, "gx-core::control::cast::list_help"),
];
