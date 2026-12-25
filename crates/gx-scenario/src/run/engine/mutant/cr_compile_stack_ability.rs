// group: CrCompileStackAbility + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_stack_ability`: wrong compiles of a
//! target that is an ability on the stack (CR 113.1c, 113.3, 113.7). A variant is a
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
    /// "Target spell or creature" takes a permanent alone (wrong, CR 115.1).
    SpellOrPermanentAsPermanent,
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
        &["115.1"],
        &["a-real-spell-no-one-can-counter-goes-back-to-its-owners-hand"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::AbilityWordTakesSpells,
        "gx-front::lower::lanes::stack_ability",
    ),
    (M::AbilitySortUnread, "gx-compile::filter::stack"),
    (M::AbilitySourceUnread, "gx-compile::filter::stack"),
    (M::SpellOrPermanentAsPermanent, "gx-front::lower::ability"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AbilityWordTakesSpells => "ability-word-takes-spells",
        M::AbilitySortUnread => "ability-sort-unread",
        M::AbilitySourceUnread => "ability-source-unread",
        M::SpellOrPermanentAsPermanent => "spell-or-permanent-as-permanent",
    }
}
