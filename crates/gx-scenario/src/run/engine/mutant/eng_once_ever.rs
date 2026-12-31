//! `gx-scenario::run::engine::mutant::eng_once_ever`: the engine point for the
//! "activate only once" mark (CR 602.5b, 400.7). A variant is a one-line wrong
//! branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngOnceEver;
    /// The offer test never finds the object's "only once" mark, so the
    /// ability stays available after it was activated (CR 602.5b).
    OnceEverMarkIgnored,
    /// An ability an effect granted keeps its "only once" mark under its
    /// routine, so two grants of one ability share a mark and a later grant
    /// meets an earlier one's use (CR 602.5c).
    OnceEverGrantKeyIgnored,
    /// The "only once" leg of an activation whose source a mana ability paying
    /// for it sacrificed fails, so the activation is rolled back (CR 113.7a,
    /// 602.2b, 601.2g).
    GoneSourceOnceLegFails,
    /// The text of a given ability that names the object that gave it finds the object that has
    /// it (CR 113.10, 201.5a).
    GiverIsTheAbilitySource,
    /// An ability an object has from a set of cards is marked by the effect that gives the set, not
    /// by its card, so another card's ability takes over its use (wrong, CR 602.5b, 611.3a).
    SetAbilityMarkedByTheEffect,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OnceEverMarkIgnored, "once-ever-mark-ignored"),
    (M::OnceEverGrantKeyIgnored, "once-ever-grant-key-ignored"),
    (M::GoneSourceOnceLegFails, "once-ever-gone-source-fails"),
    (M::GiverIsTheAbilitySource, "giver-is-the-ability-source"),
    (
        M::SetAbilityMarkedByTheEffect,
        "set-ability-marked-by-the-effect",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OnceEverMarkIgnored,
        &["602.5b"],
        &[
            "an-only-once-ability-is-not-offered-again-on-a-later-turn",
            "an-only-once-ability-stays-spent-across-control-change",
        ],
    ),
    (
        M::OnceEverGrantKeyIgnored,
        &["602.5c"],
        &[
            "two-grants-of-an-only-once-ability-each-keep-their-own-use",
            "a-grant-on-a-later-turn-is-a-new-only-once-ability",
            "a-real-creature-with-two-equal-mana-abilities-of-cards-uses-each-once",
            "a-real-creature-uses-one-colour-of-each-of-two-equal-given-mana-abilities",
            "a-real-creature-pays-with-both-of-its-equal-given-mana-abilities",
        ],
    ),
    (
        M::GoneSourceOnceLegFails,
        &["602.2b"],
        &["a-real-ability-is-paid-by-a-mana-ability-sacrificing-its-source"],
    ),
    (
        M::GiverIsTheAbilitySource,
        &["201.5a"],
        &[
            "a-real-given-ability-returns-the-equipment-that-gave-it-and-no-other",
            "a-real-given-ability-has-the-controller-of-its-aura-sacrifice-it",
            "a-real-copied-given-ability-names-the-same-equipment",
            "a-real-given-trigger-sacrifices-the-equipment-that-gave-it",
            "a-real-given-trigger-moves-the-aura-that-gave-it",
        ],
    ),
    (
        M::SetAbilityMarkedByTheEffect,
        &["602.5b"],
        &["a-real-once-each-turn-ability-of-a-set-stays-used-with-its-card"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::OnceEverMarkIgnored,
        "gx-core::control::activate::costs::loyalty",
    ),
    (
        M::OnceEverGrantKeyIgnored,
        "gx-core::control::activate::costs::grant",
    ),
    (
        M::GoneSourceOnceLegFails,
        "gx-core::control::activate::costs::loyalty",
    ),
    (
        M::GiverIsTheAbilitySource,
        "gx-core::trigger::group",
    ),
    (
        M::SetAbilityMarkedByTheEffect,
        "gx-view::chars::granted::of_set",
    ),
];
