// group: SourceSlot + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::source_slot`: the engine points for a source of damage that an ability on the stack names
//! (`gx-core::control::choose::mixed` and `departed`; CR 609.7a, 111.7). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    SourceSlot;
    /// The object that took the slot of a token that is gone is offered as a source of damage (wrong, CR 609.7a).
    ReusedSlotIsASource,
    /// A token that is gone is not offered though its ability on the stack refers to it (wrong, CR 609.7a).
    DepartedTokenForgotten,
    /// The shield made from the choice names the ability, which deals no damage itself (wrong, CR 609.7a, 113.7a).
    DepartedTokenNamesTheAbility,
    /// A token that is gone is offered whatever the choice asks of a source (wrong, CR 609.7a, 608.2h).
    DepartedTokenNotAsked,
    /// The card of an ability on the stack is offered only once it has changed zones (wrong, CR 609.7a).
    CardThatStayedForgotten,
    /// A token that is gone is offered only by its own ability (wrong, CR 609.7a).
    TokenWithoutAnAbilityForgotten,
    /// Nobody remembers how a token looked that a spell, a shield or a delayed trigger names (wrong, CR 608.2h, 609.7a).
    TokenLooksForgotten,
    /// The next turn forgets a token that is gone though a delayed trigger still names it (wrong, CR 609.7a).
    TokenForgottenNextTurn,
    /// A token stays remembered, and a choice, once nothing names it, and no two rounds of a loop look the same (wrong, CR 104.4b, 609.7a).
    TokenRememberedForNothing,
    /// The row of a token paid for an ability also names an older token of the same slot (wrong, CR 400.7, 609.7a).
    TokenTakenForAnother,
    /// The row of a token paid for an ability also names a later token of the same slot (wrong, CR 400.7, 609.7a).
    LaterTokenTakenForPaid,
    /// What may be chosen is not read again when a player leaves while the choice is open (wrong, CR 609.7a, 800.4a).
    SourcePickReadOnce,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReusedSlotIsASource, "source-pick-reads-a-reused-slot"),
    (M::DepartedTokenForgotten, "source-pick-forgets-a-departed-token"),
    (M::DepartedTokenNamesTheAbility, "departed-token-shield-names-the-ability"),
    (M::DepartedTokenNotAsked, "source-pick-asks-nothing-of-a-departed-token"),
    (M::CardThatStayedForgotten, "source-pick-forgets-a-card-that-stayed"),
    (M::TokenWithoutAnAbilityForgotten, "source-pick-forgets-a-token-without-an-ability"),
    (M::TokenLooksForgotten, "source-pick-remembers-no-token"),
    (M::TokenForgottenNextTurn, "source-pick-forgets-a-token-next-turn"),
    (M::TokenRememberedForNothing, "source-pick-remembers-a-token-nothing-names"),
    (M::TokenTakenForAnother, "source-pick-takes-one-token-for-another"),
    (M::LaterTokenTakenForPaid, "source-pick-takes-a-later-token-for-the-paid-one"),
    (M::SourcePickReadOnce, "source-pick-is-read-once"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ReusedSlotIsASource,
        &["609.7a"],
        &[
            "a-source-pick-does-not-offer-an-ability-in-the-place-of-a-token-that-is-gone",
            "a-source-pick-does-not-offer-what-took-the-place-of-a-token-that-paid-for-an-ability",
        ],
    ),
    (
        M::DepartedTokenForgotten,
        &["609.7a"],
        &["a-real-source-pick-offers-a-token-sacrificed-for-its-own-ability"],
    ),
    (
        M::DepartedTokenNamesTheAbility,
        &["609.7a"],
        &[
            "a-real-source-pick-offers-a-token-sacrificed-for-its-own-ability",
            "a-real-creature-takes-the-damage-of-a-chosen-token-that-is-gone",
        ],
    ),
    (
        M::DepartedTokenNotAsked,
        &["609.7a", "608.2h"],
        &["a-real-source-pick-asks-a-token-that-is-gone-for-its-qualities"],
    ),
    (
        M::CardThatStayedForgotten,
        &["609.7a"],
        &["a-real-source-pick-offers-the-card-of-a-graveyard-ability-on-the-stack"],
    ),
    (
        M::TokenWithoutAnAbilityForgotten,
        &["609.7a"],
        &[
            "a-real-source-pick-offers-a-token-sacrificed-for-an-ability-that-reads-its-power",
            "a-real-source-pick-offers-a-token-that-died-when-a-trigger-reads-its-size",
            "a-source-pick-offers-each-of-more-tokens-that-are-gone-than-there-are-abilities",
        ],
    ),
    (
        M::TokenLooksForgotten,
        &["609.7a"],
        &[
            "a-real-source-pick-offers-a-token-sacrificed-for-a-spell-that-reads-its-power",
            "a-real-source-pick-asks-a-token-that-paid-for-a-spell-for-its-qualities",
            "a-source-pick-offers-a-token-that-is-gone-and-that-a-spell-targets",
            "a-source-pick-offers-a-token-that-is-gone-and-that-a-waiting-shield-names",
            "a-real-source-pick-offers-a-token-that-is-gone-and-that-a-delayed-trigger-names",
            "a-real-source-pick-that-an-aura-gives-offers-a-token-that-is-gone",
        ],
    ),
    (
        M::TokenForgottenNextTurn,
        &["609.7a"],
        &["a-real-source-pick-offers-a-token-that-a-delayed-trigger-names-on-the-next-turn"],
    ),
    (
        M::TokenRememberedForNothing,
        &["104.4b", "609.7a"],
        &[
            "a-mandatory-loop-of-tokens-is-a-draw-beside-a-choice-of-a-source",
            "a-real-source-pick-offers-the-third-token-of-a-turn-given-up-for-an-ability",
        ],
    ),
    (
        M::TokenTakenForAnother,
        &["609.7a"],
        &[
            "a-source-pick-tells-the-token-an-ability-names-from-the-first-in-its-place",
            "a-source-pick-does-not-offer-the-first-token-for-a-later-one-that-paid",
        ],
    ),
    (
        M::LaterTokenTakenForPaid,
        &["609.7a"],
        &["a-source-pick-does-not-offer-a-later-token-for-the-one-that-paid"],
    ),
    (
        M::SourcePickReadOnce,
        &["609.7a"],
        &[
            "a-source-pick-is-read-again-when-a-player-leaves",
            "a-source-pick-that-passes-to-another-player-still-offers-a-token-that-is-gone",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ReusedSlotIsASource, "gx-core::control"),
    (M::DepartedTokenForgotten, "gx-core::control"),
    (M::DepartedTokenNamesTheAbility, "gx-core::control"),
    (M::DepartedTokenNotAsked, "gx-core::control"),
    (M::CardThatStayedForgotten, "gx-core::control"),
    (M::TokenWithoutAnAbilityForgotten, "gx-core::control"),
    (M::TokenLooksForgotten, "gx-core::act"),
    (M::TokenForgottenNextTurn, "gx-core::control"),
    (M::TokenRememberedForNothing, "gx-core::act"),
    (M::TokenTakenForAnother, "gx-core::control"),
    (M::LaterTokenTakenForPaid, "gx-core::control"),
    (M::SourcePickReadOnce, "gx-core::control"),
];
