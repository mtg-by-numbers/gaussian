// group: EngMeld + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_meld`: the engine points for meld
//! cards (CR 701.42, 713). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngMeld;
    /// Two meld cards that are not the two of one pair meld anyway (wrong,
    /// CR 701.42b).
    MeldIgnoresPair,
    /// The second card of a melded pair stays in exile beside the melded
    /// permanent (wrong, CR 701.42a).
    MeldSecondCardStays,
    /// A meld card on the battlefield transforms like a double-faced card
    /// (wrong, CR 713.1c).
    MeldCardTransforms,
    /// A melded permanent's mana value is its first front face's alone, not
    /// the sum of both (wrong, CR 713.5c).
    MeldManaValueOneHalf,
    /// A melded permanent that leaves the battlefield takes only one of its two
    /// cards with it (wrong, CR 713.8).
    PileLeavesOneCard,
    /// A filter that asks for the source's meld partner reads no partner, so it
    /// names nothing (wrong, CR 701.42b).
    MeldPartnerUnread,
    /// A meld takes a partner another player controls or owns (wrong,
    /// CR 701.42a).
    MeldTakesOthersCards,
    /// A meld trigger's intervening-if count drops the partner's name, so any
    /// creature of the same type makes the ability trigger (wrong, CR 701.42b,
    /// 603.4).
    MeldCondIgnoresPartner,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MeldIgnoresPair, "meld-ignores-pair"),
    (M::MeldSecondCardStays, "meld-second-card-stays"),
    (M::MeldCardTransforms, "meld-card-transforms"),
    (M::MeldManaValueOneHalf, "meld-mana-value-one-half"),
    (M::PileLeavesOneCard, "pile-leaves-one-card"),
    (M::MeldPartnerUnread, "meld-partner-unread"),
    (M::MeldTakesOthersCards, "meld-takes-others-cards"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::MeldCondIgnoresPartner => Some("meld-cond-ignores-partner"),
        _ => None,
    }
}

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MeldIgnoresPair,
        &["701.42b"],
        &["two-cards-that-are-not-a-meld-pair-do-not-meld"],
    ),
    (
        M::MeldSecondCardStays,
        &["701.42a"],
        &["two-melded-cards-are-one-permanent-with-the-combined-face-and-the-summed-mana-value"],
    ),
    (
        M::MeldCardTransforms,
        &["713.1c"],
        &["a-meld-card-told-to-transform-stays-as-it-is"],
    ),
    (
        M::MeldManaValueOneHalf,
        &["713.5c"],
        &["two-melded-cards-are-one-permanent-with-the-combined-face-and-the-summed-mana-value"],
    ),
    (
        M::PileLeavesOneCard,
        &["713.8"],
        &["a-melded-permanent-that-dies-puts-both-of-its-cards-into-the-graveyard"],
    ),
    (
        M::MeldPartnerUnread,
        &["701.42b"],
        &[
            "a-meld-card-finds-the-partner-its-program-names-among-same-kind-cards",
            "a-real-activated-meld-pair-exiles-and-melds-into-the-combined-face",
            "a-real-triggered-meld-pair-melds-at-beginning-of-combat",
        ],
    ),
    (
        M::MeldTakesOthersCards,
        &["701.42a"],
        &["a-card-another-player-controls-is-not-melded"],
    ),
    (
        M::MeldCondIgnoresPartner,
        &["701.42b"],
        &["a-real-triggered-meld-does-not-trigger-without-its-named-partner"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MeldIgnoresPair, "gx-core::exec"),
    (M::MeldSecondCardStays, "gx-core::exec"),
    (M::MeldCardTransforms, "gx-core::exec"),
    (M::MeldManaValueOneHalf, "gx-view::chars"),
    (M::PileLeavesOneCard, "gx-state::event::emit::pile"),
    (M::MeldPartnerUnread, "gx-core::filter_cx"),
    (M::MeldTakesOthersCards, "gx-core::exec"),
    (M::MeldCondIgnoresPartner, "gx-compile::routine::flow::row"),
];
