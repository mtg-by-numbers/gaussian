//! `gx-scenario::run::engine::mutant::cr_compile_a`: lane A's wrong compiles, the wrong
//! engines that break the producer itself (docs/hld/16-scenarios.md, "Oracle
//! faces"). A variant is a one-line wrong branch in `gx-front` or
//! `gx-compile` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it). To add one: add the
//! variant to `group!`, a `toggle` arm, a `SCOPED` row (CR ids, the scenario
//! stems that must fail on it) and a `HOMES` row, and the toggle call site.

group! {
    CrCompileA;
    /// The compile gives a mana cost only its coloured pips' colours, so a
    /// hybrid or Phyrexian symbol colours nothing (CR 202.2d).
    HybridSymbolsGiveNoColour,
    /// The compile counts a `{2/c}` hybrid symbol as its smallest component,
    /// 1, not its largest, 2 (CR 202.3f).
    HybridManaValueSmallest,
    /// The compile counts a Phyrexian symbol as 0 mana value, not 1 (CR 202.3g).
    PhyrexianManaValueZero,
    /// The lowering drops an activated ability's "only as a sorcery" limit,
    /// so it is offered in any step (CR 307.5, 602.5d).
    SorceryRestrictionDropped,
    /// The compile lowers a counted-size characteristic-defining ability as an
    /// ordinary layer-7c pump, which functions on the battlefield only, not
    /// in every zone (CR 113.6a, 604.3).
    CdaCountBattlefieldStatic,
    /// The lowering reads the planeswalker type of a card-type list as the
    /// sorcery type, so a "permanent card" is also a sorcery card (CR 110.4a).
    PermanentCardPlaneswalkerAsSorcery,
    /// The lowering reads a token filter as a spell filter, so "not a token",
    /// the release's reading of "card", takes a token (CR 108.2, 108.2b).
    TokenFilterReadsSpell,
    /// The compile turns a "no maximum hand size" seat rule into a row with no
    /// kind, so the permanent gives its controller no ability (CR 113.1b).
    NoMaxHandGrantsNothing,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HybridSymbolsGiveNoColour,
        &["202.2d"],
        &["hybrid-and-phyrexian-symbols-give-all-their-colours"],
    ),
    (
        M::HybridManaValueSmallest,
        &["202.3f"],
        &["a-hybrid-symbol-counts-its-largest-component"],
    ),
    (
        M::PhyrexianManaValueZero,
        &["202.3g"],
        &["each-phyrexian-symbol-contributes-one"],
    ),
    (
        M::SorceryRestrictionDropped,
        &["307.5"],
        &["only-as-a-sorcery-needs-a-main-phase-of-your-turn"],
    ),
    (
        M::CdaCountBattlefieldStatic,
        &["113.6a"],
        &["a-characteristic-defining-size-works-in-the-graveyard"],
    ),
    (
        M::PermanentCardPlaneswalkerAsSorcery,
        &["110.4a"],
        &["a-permanent-card-is-a-card-of-a-permanent-type"],
    ),
    (
        M::TokenFilterReadsSpell,
        &["108.2", "108.2b"],
        &["a-token-is-not-a-card-for-card-text"],
    ),
    (
        M::NoMaxHandGrantsNothing,
        &["113.1b"],
        &["a-permanent-can-give-its-controller-an-ability"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::HybridSymbolsGiveNoColour, "gx-compile::layout"),
    (M::HybridManaValueSmallest, "gx-compile::layout"),
    (M::PhyrexianManaValueZero, "gx-compile::layout"),
    (M::SorceryRestrictionDropped, "gx-front::lower::ability"),
    (M::CdaCountBattlefieldStatic, "gx-compile::cda"),
    (M::PermanentCardPlaneswalkerAsSorcery, "gx-front::lower::filter"),
    (M::TokenFilterReadsSpell, "gx-front::lower::filter"),
    (M::NoMaxHandGrantsNothing, "gx-compile::player_rule"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::HybridSymbolsGiveNoColour => "hybrid-symbols-give-no-colour",
        M::HybridManaValueSmallest => "hybrid-mana-value-smallest",
        M::PhyrexianManaValueZero => "phyrexian-mana-value-zero",
        M::SorceryRestrictionDropped => "sorcery-restriction-dropped",
        // The same wrong compile as `cr_compile_b::CdaSizeAsModifier` (one toggle per break).
        M::CdaCountBattlefieldStatic => "cda-size-as-modifier",
        M::PermanentCardPlaneswalkerAsSorcery => "permanent-card-planeswalker-as-sorcery",
        M::TokenFilterReadsSpell => "token-filter-reads-spell",
        M::NoMaxHandGrantsNothing => "no-max-hand-grants-nothing",
    }
}
