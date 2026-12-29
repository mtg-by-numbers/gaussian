// group: EventFacts + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::event_facts`: wrong engines of what a trigger's event tells beside its
//! object: the card an explore revealed (CR 701.44a), what a permanent transformed into (CR 701.27f), the excess of
//! damage (CR 120.10), the copy that makes abilities trigger again (CR 603.2d) and the creature whose player's
//! step it is (CR 303.4).

group! {
    EventFacts;
    /// Copying a spell makes no ability trigger an additional time (wrong, CR 603.2d, 707.10).
    CopyCausesNoExtraTrigger,
    /// Every card an explore reveals is a land card (wrong, CR 701.44a).
    ExploredCardIsALand,
    /// "Transforms into a non-Human creature" hears each transform (wrong, CR 701.27f).
    TransformsIntoAnything,
    /// Any damage is excess damage (wrong, CR 120.10).
    AnyDamageIsExcess,
    /// "Excess noncombat damage" hears combat damage too (wrong, CR 120.10).
    ExcessOfCombatToo,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::CopyCausesNoExtraTrigger, "extra-trigger-hears-no-copy")];

/// The toggle a wrong compile turns on in `gx_compile::toggle`; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ExploredCardIsALand => Some("explored-card-is-a-land"),
        M::TransformsIntoAnything => Some("transforms-into-anything"),
        M::AnyDamageIsExcess => Some("excess-event-is-any-damage"),
        M::ExcessOfCombatToo => Some("excess-of-combat-too"),
        M::CopyCausesNoExtraTrigger => None,
    }
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CopyCausesNoExtraTrigger,
        &["707.10"],
        &["a-real-copy-of-a-spell-makes-each-magecraft-ability-trigger-twice"],
    ),
    (
        M::ExploredCardIsALand,
        &["701.44a"],
        &[
            "a-real-creature-that-explores-another-card-puts-a-counter-on-the-one-that-hears-it",
            "a-real-creature-that-explores-another-card-into-the-graveyard-is-heard-too",
        ],
    ),
    (
        M::TransformsIntoAnything,
        &["113.3c", "701.27f"],
        &[
            "a-real-creature-that-transforms-into-a-human-makes-no-wolf",
            "a-real-token-that-transforms-into-a-phyrexian-gets-a-counter",
        ],
    ),
    (
        M::AnyDamageIsExcess,
        &["120.10"],
        &["a-real-spell-with-just-lethal-damage-makes-no-treasure"],
    ),
    (
        M::ExcessOfCombatToo,
        &["120.10"],
        &["a-real-excess-of-combat-damage-makes-no-treasure"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopyCausesNoExtraTrigger, "gx-core::trigger::again"),
    (M::ExploredCardIsALand, "gx-compile::routine::seam"),
    (M::TransformsIntoAnything, "gx-front::lower::ability"),
    (M::AnyDamageIsExcess, "gx-compile::dmgtrig"),
    (M::ExcessOfCombatToo, "gx-front::lower::dmgtrig"),
];
