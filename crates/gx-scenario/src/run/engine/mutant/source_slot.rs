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
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReusedSlotIsASource, "source-pick-reads-a-reused-slot"),
    (M::DepartedTokenForgotten, "source-pick-forgets-a-departed-token"),
    (M::DepartedTokenNamesTheAbility, "departed-token-shield-names-the-ability"),
    (M::DepartedTokenNotAsked, "source-pick-asks-nothing-of-a-departed-token"),
    (M::CardThatStayedForgotten, "source-pick-forgets-a-card-that-stayed"),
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
        &["a-real-source-pick-offers-a-token-sacrificed-for-its-own-ability"],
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
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ReusedSlotIsASource, "gx-core::control"),
    (M::DepartedTokenForgotten, "gx-core::control"),
    (M::DepartedTokenNamesTheAbility, "gx-core::control"),
    (M::DepartedTokenNotAsked, "gx-core::control"),
    (M::CardThatStayedForgotten, "gx-core::control"),
];
