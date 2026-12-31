// group: EngYardCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_yard_cost`: wrong engines for a card
//! cast from its owner's graveyard for a cost of its own (CR 601.3, 118.9).
//! The variant turns on a compile toggle that breaks half of what the id says.

group! {
    EngYardCost;
    /// The compiled permission drops the cost's sacrifice leg, so nothing is
    /// sacrificed (CR 118.9, 601.2h).
    LegDropped,
    /// A spell cast for its mayhem cost does not remember that it was (wrong, CR 702.187b).
    MayhemCostNotMarked,
    /// Any alternative cost paid is taken for the one that is asked for (wrong, CR 118.9).
    AltPaidAnyCost,
    /// A spell forgets that its card was a foretold one (wrong, CR 702.143c).
    ForetoldIsForgotten,
    /// A card that asks whether it was kicked twice takes one kick (wrong, CR 702.33d).
    KickedTwiceAsksOneKick,
    /// A cost paid in an earlier turn counts as paid this turn (wrong, CR 702.190a).
    CostPaidThisTurnAnyTurn,
    /// Parts to pay in addition to the other costs are paid in place of the mana cost (CR 118.8).
    AddedInsteadOfManaCost,
    /// A permission to cast the card from the graveyard under a condition holds always (CR 601.3).
    ConditionDropped,
    /// Any player may cast a card from exile that lets its owner do it (CR 109.5, 113.6b).
    ExileOwnAnybodys,
    /// A card exiled face down still has its permission to be cast from there (CR 406.3a).
    ExileOwnFaceDown,
    /// A permission to cast a card from a graveyard holds in exile too (CR 113.6b).
    ExileOwnByYards,
    /// The life that such a cast costs beside its other part is not paid (CR 601.2h).
    SecondPartDropped,
    /// A card is listed as castable from the graveyard by the one part of the cost, and not by the life beside it
    /// (CR 118.3).
    SecondPartUnasked,
    /// A permission to cast the cards its player owns among those exiled with it is for the others too (CR 108.3).
    ExiledOwnerUnread,
    /// A permission to cast creature spells from among those cards is for each of them (CR 601.3e).
    ExiledSpellsUnread,
}

/// The engine points: `gx-state::facts` reads the first, `cast/origin/escape.rs` the second, `cast/origin/yard.rs` the exile
/// ones, `cast/origin/foretell.rs` the foretold one.
pub const POINTS: &[(M, &str)] = &[
    (M::AltPaidAnyCost, "alt-paid-any-cost"),
    (M::MayhemCostNotMarked, "mayhem-cost-not-marked"),
    (M::ForetoldIsForgotten, "foretold-is-forgotten"),
    (M::ExileOwnAnybodys, "exile-own-anybodys"),
    (M::ExileOwnFaceDown, "exile-own-face-down"),
    (M::ExileOwnByYards, "exile-own-by-yards"),
    (M::SecondPartUnasked, "yard-cost-second-part-unasked"),
    (M::ExiledOwnerUnread, "exile-rule-owner-unread"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::LegDropped => Some("yard-cost-leg-dropped"),
        M::KickedTwiceAsksOneKick => Some("kicked-twice-asks-one-kick"),
        M::CostPaidThisTurnAnyTurn => Some("cost-paid-this-turn-any-turn"),
        M::MayhemCostNotMarked | M::AltPaidAnyCost | M::ForetoldIsForgotten => None,
        M::AddedInsteadOfManaCost => Some("yard-own-cost-dropped"),
        M::ConditionDropped => Some("yard-condition-dropped"),
        M::ExileOwnAnybodys | M::ExileOwnFaceDown | M::ExileOwnByYards => None,
        M::SecondPartDropped => Some("yard-cost-second-part-dropped"),
        M::ExiledSpellsUnread => Some("exile-permit-spells-unread"),
        M::SecondPartUnasked | M::ExiledOwnerUnread => None,
    }
}

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LegDropped,
        &["118.3", "601.2f", "601.2h"],
        &[
            "a-real-creature-casts-from-the-graveyard-sacrificing-two-creatures",
            "a-real-creature-in-a-graveyard-is-cast-for-its-own-cost-and-a-discard",
            "a-real-creature-in-a-graveyard-is-cast-by-exiling-another-creature-card",
        ],
    ),
    (
        M::AddedInsteadOfManaCost,
        &["601.2f", "601.2h"],
        &[
            "a-real-creature-in-a-graveyard-is-cast-for-its-own-cost-and-a-discard",
            "a-real-creature-in-a-graveyard-is-cast-by-exiling-another-creature-card",
        ],
    ),
    (
        M::SecondPartDropped,
        &["601.2h"],
        &[
            "a-real-scarecrow-in-a-graveyard-is-cast-for-two-life-and-an-artifact",
            "a-real-card-in-a-graveyard-is-cast-for-life-and-a-discard",
        ],
    ),
    (
        M::SecondPartUnasked,
        &["118.3"],
        &["a-real-scarecrow-in-a-graveyard-is-not-cast-with-one-life"],
    ),
    (
        M::ExiledOwnerUnread,
        &["607.2a"],
        &["a-real-elf-has-creature-cards-of-its-player-cast-that-it-exiled"],
    ),
    (
        M::ExiledSpellsUnread,
        &["607.2a"],
        &["a-real-elf-has-creature-cards-of-its-player-cast-that-it-exiled"],
    ),
    (
        M::ConditionDropped,
        &["113.6", "702.178a"],
        &[
            "a-real-creature-is-cast-from-a-graveyard-only-in-a-turn-its-owner-gained-life",
            "a-real-creature-is-cast-from-a-graveyard-while-its-owner-controls-a-green-permanent",
            "a-real-aura-is-cast-from-a-graveyard-at-max-speed-only",
        ],
    ),
    (
        M::ExileOwnAnybodys,
        &["113.6b"],
        &["a-real-creature-is-cast-from-exile-by-its-owner-and-nobody-else"],
    ),
    (
        M::ExileOwnFaceDown,
        &["406.3a"],
        &["a-real-creature-exiled-face-down-is-not-castable-by-its-own-permission"],
    ),
    (
        M::ExileOwnByYards,
        &["113.6b"],
        &["a-real-creature-is-cast-from-the-one-zone-its-permission-names"],
    ),
    (
        M::MayhemCostNotMarked,
        &["702.187b"],
        &["a-real-sorcery-cast-for-its-mayhem-cost-shrinks-only-the-opponents-creatures"],
    ),
    (
        M::AltPaidAnyCost,
        &["702.187b", "702.176a", "702.152a"],
        &[
            "a-real-copy-cast-for-its-mayhem-cost-did-not-pay-the-evoke-cost-it-copies",
            "a-real-dashed-creature-that-copies-an-impending-one-is-a-creature",
            "a-real-dashed-creature-that-copies-a-blitz-one-draws-no-card-as-it-dies",
        ],
    ),
    (
        M::ForetoldIsForgotten,
        &["702.143c"],
        &[
            "a-real-instant-looks-at-two-cards-only-if-it-was-foretold",
            "a-real-sorcery-returns-each-creature-of-the-type-only-if-it-was-foretold",
        ],
    ),
    (
        M::KickedTwiceAsksOneKick,
        &["702.33d"],
        &["a-real-creature-kicked-once-deals-damage-once-and-kicked-twice-two-times"],
    ),
    (
        M::CostPaidThisTurnAnyTurn,
        &["702.190a"],
        &["a-real-sneak-cost-counts-as-paid-only-in-the-turn-it-was-paid"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LegDropped, "gx-compile::casting::yard"),
    (M::MayhemCostNotMarked, "gx-core::control::cast::origin::escape"),
    (M::AltPaidAnyCost, "gx-state::facts"),
    (M::ForetoldIsForgotten, "gx-core::control::cast::origin::foretell"),
    (M::KickedTwiceAsksOneKick, "gx-front::lower::flow"),
    (M::CostPaidThisTurnAnyTurn, "gx-front::lower::flow"),
    (M::AddedInsteadOfManaCost, "gx-compile::casting::yard"),
    (M::ConditionDropped, "gx-compile::casting::yard"),
    (M::ExileOwnAnybodys, "gx-core::control::cast::origin::yard"),
    (M::ExileOwnFaceDown, "gx-core::control::cast::origin::yard"),
    (M::ExileOwnByYards, "gx-core::control::cast::origin::yard"),
    (M::SecondPartDropped, "gx-compile::casting::yard"),
    (M::ExiledOwnerUnread, "gx-core::control::cast::origin::exile_rule"),
    (M::ExiledSpellsUnread, "gx-compile::routine::m1p_permit"),
    (M::SecondPartUnasked, "gx-core::control::cast::origin::escape"),
];
