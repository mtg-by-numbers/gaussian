// group: CountExt + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::count_ext`: the wrong layer walk for the
//! tests a count word's `ext` carries (CR 604.3a, 613.4c): the attachment test,
//! the host test and the colour test.

group! {
    CountExt;
    /// A count of objects "attached to it" ignores the attachment: every
    /// Aura on the battlefield counts, whatever it is attached to (CR 301.5,
    /// 303.4, 613.4c).
    CountAttachedIgnored,
    /// A count of permanents "of a colour" ignores the colour: every
    /// permanent counts (CR 105.2, 604.3a).
    CountColourIgnored,
    /// A count of "the counters on it" reads the object the source is
    /// attached to, not the source (CR 122.1, 604.3).
    CountersOnItReadHost,
    /// A count of objects "attached to a creature" ignores the host's types:
    /// an Aura on a land counts (CR 301.5, 303.4, 613.4c).
    CountHostTestIgnored,
    /// "Each poison counter your opponents have" counts the controller's own too (CR 102.3, 122.1).
    OpponentsCountersCountOwn,
    /// "Each poison counter your opponents have" counts a player's who left the game (CR 800.4a).
    OpponentsCountersCountTheLost,
    /// "Each counter on it" counts the +1/+1 counters alone (CR 122.1).
    EveryCounterReadsPlusOne,
    /// A size by a life total, a hand, a graveyard, a party or the cards exiled with its source is
    /// not worked out again as that life total or link moves (CR 604.3, 611.3a).
    SizeAmountNotRewalked,
    /// "The exiled card's power" asks for a creature card, "the exiled creature card's" does not
    /// (CR 208.3a, 607.2a).
    LinkedSizeCreatureTestSwapped,
    /// "Gets -X/-X, where X is your life total" with a life total below 0 is a bonus (CR 107.1b).
    NegativeBonusNotZero,
    /// A size that is one number for each object (its counters, its types) is worked out for none of
    /// them (CR 613.4c).
    SizeOfEachReadOnce,
    /// "Each other creature that shares a type with it" counts the creature itself (CR 205.3m).
    SharingSizeCountsItself,
    /// "Each other creature you control that shares a type with it" counts everybody's (CR 109.4).
    SharingSizeAnyController,
    /// "Each Aura and Equipment attached to it" counts the Auras alone (CR 301.5, 303.4).
    OnHostFirstSubtypeOnly,
    /// "For every seven cards", "half the number of" is not divided (CR 107.1a).
    SizeCountNotDivided,
    /// "Each other" of a quality counts the object itself, one number for all (CR 613.4c).
    EachOtherCountsItself,
    /// A size that counts by the filter beside its static counts all its controller has (CR 613.4c).
    StaticSizeFilterIgnored,
    /// Each permanent a size is summed over adds 1 (CR 107.1a, 202.3, 122.1).
    StaticSizeSumCountsObjects,
    /// A permanent of three colours or more is a colour pair too (CR 105.5).
    ColourPairsOfAnyGoldObject,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CountAttachedIgnored, "count-attached-test-ignored"),
    (M::CountColourIgnored, "count-colour-test-ignored"),
    (M::CountersOnItReadHost, "count-counters-of-host"),
    (M::CountHostTestIgnored, "count-host-test-ignored"),
    (M::OpponentsCountersCountOwn, "opponents-counters-count-own"),
    (
        M::OpponentsCountersCountTheLost,
        "opponents-counters-count-the-lost",
    ),
    (
        M::EveryCounterReadsPlusOne,
        "count-every-counter-plus-one-only",
    ),
    (M::SizeAmountNotRewalked, "size-amount-not-rewalked"),
    (
        M::LinkedSizeCreatureTestSwapped,
        "linked-size-creature-test-swapped",
    ),
    (M::NegativeBonusNotZero, "negative-bonus-not-zero"),
    (M::SizeOfEachReadOnce, "size-of-each-read-once"),
    (M::SharingSizeCountsItself, "sharing-size-counts-itself"),
    (M::SharingSizeAnyController, "sharing-size-any-controller"),
    (M::OnHostFirstSubtypeOnly, "on-host-first-subtype-only"),
    (M::SizeCountNotDivided, "size-count-not-divided"),
    (M::StaticSizeFilterIgnored, "static-size-filter-ignored"),
    (
        M::StaticSizeSumCountsObjects,
        "static-size-sum-counts-objects",
    ),
    (
        M::ColourPairsOfAnyGoldObject,
        "colour-pairs-of-any-gold-object",
    ),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountAttachedIgnored,
        &["613.4c"],
        &["a-real-pump-counts-the-auras-attached-to-it"],
    ),
    (
        M::CountColourIgnored,
        &["613.1e"],
        &["a-real-cda-counts-the-permanents-of-a-colour-you-control"],
    ),
    (
        M::CountersOnItReadHost,
        &["613.4c", "702.32a"],
        &["a-real-pump-counts-the-counters-on-its-source", "a-real-creature-is-as-big-as-its-fade-counters",
 "a-real-size-reads-its-own-counters-and-not-its-hosts-or-another-kind"],
    ),
    (
        M::CountHostTestIgnored,
        &["613.4c"],
        &["a-real-aura-pumps-by-the-auras-you-control-on-creatures"],
    ),
    (
        M::OpponentsCountersCountOwn,
        &["613.4c"],
        &["a-real-size-counts-the-poison-counters-of-the-opponents-still-in-the-game", "a-real-size-counts-the-cards-in-the-opponents-hands", "a-real-equipment-counts-its-controllers-opponents-and-party", "a-real-size-reads-the-counters-its-source-or-its-opponents-have"],
    ),
    (
        M::OpponentsCountersCountTheLost,
        &["613.4c"],
        &["a-real-size-counts-the-poison-counters-of-the-opponents-still-in-the-game",  "a-real-equipment-counts-its-controllers-opponents-and-party", "a-real-size-reads-the-counters-its-source-or-its-opponents-have", "a-real-size-is-twenty-less-the-greatest-life-total"],
    ),
    (
        M::EveryCounterReadsPlusOne,
        &["613.4c"],
        &["a-real-size-counts-counters-of-every-kind-on-its-source", "a-real-size-reads-the-counters-its-source-or-its-opponents-have"],
    ),
    (
        M::SizeAmountNotRewalked,
        &["613.4c", "607.2a"],
        &["a-real-size-follows-its-controllers-life-total", "a-real-base-size-is-its-controllers-life-total", "a-real-size-is-twenty-less-the-greatest-life-total", "a-real-size-counts-the-cards-exiled-until-it-leaves"],
    ),
    (
        M::LinkedSizeCreatureTestSwapped,
        &["607.2a"],
        &["a-real-equipment-gives-the-power-of-the-card-it-exiled", "a-real-size-adds-the-size-of-the-creature-card-it-exiled"],
    ),
    (M::NegativeBonusNotZero, &["107.1b"], &["a-real-bonus-by-a-negative-number-is-by-zero"]),
    (M::SizeOfEachReadOnce, &["613.4c"], &["a-real-equipment-counts-its-controllers-creatures-of-a-type-of-its-host", "a-real-aura-counts-twice-every-other-creature-of-a-type-of-its-host", "a-real-artifact-counts-the-namesakes-of-each-of-your-creatures", "a-real-size-counts-the-counters-on-each-object-it-changes", "a-real-size-counts-the-other-creatures-that-share-a-type", "a-real-size-counts-the-creature-types-of-each-object", "a-real-size-counts-the-mana-value-or-the-colours-of-its-host", "a-real-static-makes-artifacts-and-enchantments-as-big-as-their-mana-value", "a-real-static-makes-five-enchantments-creatures-as-big-as-their-mana-value"]),
    (M::SharingSizeCountsItself, &["613.4c", "704.5j"], &["a-real-size-counts-the-other-creatures-that-share-a-type", "a-real-equipment-counts-its-controllers-creatures-of-a-type-of-its-host", "a-real-aura-counts-twice-every-other-creature-of-a-type-of-its-host", "a-real-artifact-counts-the-namesakes-of-each-of-your-creatures", "a-real-artifact-keeps-two-legends-and-counts-each-for-the-other"]),
    (M::SharingSizeAnyController, &["613.4c"], &["a-real-equipment-counts-its-controllers-creatures-of-a-type-of-its-host", "a-real-artifact-counts-the-namesakes-of-each-of-your-creatures"]),
    (M::OnHostFirstSubtypeOnly, &["613.4c"], &["a-real-size-counts-the-auras-and-equipment-on-its-host"]),
    (M::SizeCountNotDivided, &["613.4c"], &["a-real-size-counts-every-seven-cards-and-half-the-forests"]),
    (M::EachOtherCountsItself, &["613.4c"], &["a-real-size-counts-each-other-permanent-of-its-own-kind", "a-real-power-counts-each-other-skeleton-its-controller-controls"]),
    (M::StaticSizeFilterIgnored, &["613.4c", "604.3a"], &["a-real-power-counts-the-transformed-permanents-you-control", "a-real-size-counts-the-others-with-a-plus-counter-and-follows-each-counter", "a-real-power-counts-the-other-modified-creatures-as-attachments-move", "a-real-creature-defines-power-by-artifact-creatures-you-control", "a-real-creature-defines-power-by-colourless-creatures-you-control", "a-real-size-is-the-number-of-spirits-and-enchantments-on-both-faces", "a-real-creature-defines-power-by-opponents-nonbasic-lands", "a-real-creature-defines-pt-by-non-wall-creatures-you-control", "a-real-creature-defines-pt-by-creatures-sharing-its-name", "a-real-creature-defines-pt-by-opponents-permanents-of-chosen-color"]),
    (M::ColourPairsOfAnyGoldObject, &["105.5"], &["a-real-hit-counts-the-colour-pairs-among-your-permanents"]),
    (M::StaticSizeSumCountsObjects, &["613.4c", "604.3a"], &["a-real-equipment-token-counts-the-quest-counters-among-its-controllers-permanents", "a-real-size-counts-the-plus-counters-on-the-other-creatures-you-control", "a-real-creature-is-as-big-as-the-mana-values-of-your-other-creatures"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CountAttachedIgnored, "gx-view::derive"),
    (M::CountColourIgnored, "gx-view::derive"),
    (M::CountersOnItReadHost, "gx-view::derive"),
    (M::CountHostTestIgnored, "gx-view::derive"),
    (M::OpponentsCountersCountOwn, "gx-view::derive"),
    (M::OpponentsCountersCountTheLost, "gx-view::derive"),
    (M::EveryCounterReadsPlusOne, "gx-view::derive"),
    (M::SizeAmountNotRewalked, "gx-view::derive"),
    (M::LinkedSizeCreatureTestSwapped, "gx-view::derive"),
    (M::NegativeBonusNotZero, "gx-view::derive"),
    (M::SizeOfEachReadOnce, "gx-view::derive"),
    (M::SharingSizeCountsItself, "gx-view::derive"),
    (M::SharingSizeAnyController, "gx-view::derive"),
    (M::OnHostFirstSubtypeOnly, "gx-view::derive"),
    (M::SizeCountNotDivided, "gx-view::derive"),
    (M::EachOtherCountsItself, "gx-front::lower::statics"),
    (M::StaticSizeFilterIgnored, "gx-view::derive"),
    (M::StaticSizeSumCountsObjects, "gx-view::derive"),
    (M::ColourPairsOfAnyGoldObject, "gx-core::exec::query"),
];

/// The wrong lowering a variant turns on while the oracle card table is built.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::EachOtherCountsItself => Some("each-other-counts-itself"),
        _ => None,
    }
}
