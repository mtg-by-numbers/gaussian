// group: CrCompileStackAbility + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_stack_ability`: wrong compiles of a
//! target that is an ability on the stack (CR 113.1c, 113.3, 113.7), or a spell or ability
//! by what it targets (CR 115.7a, 115.9). A variant is a
//! one-line wrong branch behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it).

group! {
    CrCompileStackAbility;
    /// "Target ability" takes a spell too (wrong, CR 113.1c, 115.1).
    AbilityWordTakesSpells,
    /// "Activated ability" takes a triggered one, and the reverse (wrong, CR 113.3b, 113.3c).
    AbilitySortUnread,
    /// "From an artifact source" is asked of the ability, which has no types (wrong,
    /// CR 113.1c, 113.7).
    AbilitySourceUnread,
    /// "Target spell or creature" takes a permanent alone, and any target of several zones
    /// one zone (wrong, CR 115.1).
    SpellOrPermanentAsPermanent,
    /// "That targets a creature you control" takes a spell at any player (wrong, CR 115.9b).
    SpellTargetUnread,
    /// "Change the target" lets the target stay as it is (wrong, CR 115.7a).
    MustChangeTargetOptional,
    /// "Counter target ability and destroy that artifact" acts on the ability, not on its source
    /// (wrong, CR 113.7).
    SourceOfAbilityIsAbility,
    /// A spell with one target and another for each kick is cast with nothing to target (wrong,
    /// CR 601.2c, 115.1a).
    KickedWordNeedsNone,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AbilityWordTakesSpells,
        &["701.6a"],
        &["a-real-counter-of-an-ability-leaves-its-source-where-it-is"],
    ),
    (
        M::AbilitySortUnread,
        &["113.3b", "113.3c"],
        &["a-real-counter-of-an-activated-ability-takes-no-trigger-and-no-spell"],
    ),
    (
        M::AbilitySourceUnread,
        &["113.7"],
        &[
            "a-real-copy-of-an-ability-asks-what-its-source-is",
            "a-real-ability-from-a-noncreature-source-is-countered",
            "a-real-copy-of-an-ability-from-a-legend-that-is-no-commander",
        ],
    ),
    (
        M::SpellOrPermanentAsPermanent,
        &["115.1a"],
        &[
            "a-real-spell-no-one-can-counter-goes-back-to-its-owners-hand",
            "a-real-spell-or-permanent-target-changes-its-kind-in-a-copy",
            "a-real-spell-or-permanent-target-changes-its-kind-when-changed",
            "a-real-target-of-three-zones-takes-a-land-card-in-a-graveyard",
            "a-real-target-in-a-graveyard-or-exile-asks-each-zone-its-own-words",
            "a-real-angel-exiles-creatures-of-the-battlefield-and-of-graveyards",
            "a-real-angel-does-not-exile-a-target-that-died",
            "a-real-instant-returns-a-nonland-permanent-or-suspended-card",
            "a-real-creature-changes-time-counters-on-a-permanent-or-suspended-card",
        ],
    ),
    (
        M::SpellTargetUnread,
        &["115.9b"],
        &[
            "a-real-counter-asks-what-a-spell-or-ability-targets",
            "a-real-spell-that-targets-this-creature-is-countered",
        ],
    ),
    (
        M::MustChangeTargetOptional,
        &["115.7a"],
        &[
            "a-real-change-of-a-target-has-to-name-another-one",
            "a-real-target-of-an-ability-is-changed",
        ],
    ),
    (
        M::SourceOfAbilityIsAbility,
        &["113.7"],
        &[
            "a-real-artifact-is-destroyed-with-its-countered-ability",
            "a-real-permanent-whose-ability-was-countered-is-destroyed",
            "a-real-permanent-cant-use-its-abilities-after-one-was-countered",
        ],
    ),
    (
        M::KickedWordNeedsNone,
        &["115.1a"],
        &["a-real-multikicked-spell-needs-its-first-target"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AbilityWordTakesSpells, "gx-front::lower::filter"),
    (M::AbilitySortUnread, "gx-compile::filter::stack"),
    (M::AbilitySourceUnread, "gx-compile::filter::stack"),
    (M::SpellOrPermanentAsPermanent, "gx-front::lower::ability"),
    (M::SpellTargetUnread, "gx-compile::filter::stack"),
    (
        M::MustChangeTargetOptional,
        "gx-compile::routine::copy_spell",
    ),
    (M::SourceOfAbilityIsAbility, "gx-compile::routine::guards"),
    (M::KickedWordNeedsNone, "gx-compile::layout::upto"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AbilityWordTakesSpells => "ability-word-takes-spells",
        M::AbilitySortUnread => "ability-sort-unread",
        M::AbilitySourceUnread => "ability-source-unread",
        M::SpellOrPermanentAsPermanent => "spell-or-permanent-as-permanent",
        M::SpellTargetUnread => "spell-target-unread",
        M::MustChangeTargetOptional => "must-change-target-optional",
        M::SourceOfAbilityIsAbility => "source-of-ability-is-ability",
        M::KickedWordNeedsNone => "kicked-word-needs-none",
    }
}
