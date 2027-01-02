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
    /// The compile drops a cast trigger's "that targets this creature" test,
    /// so it triggers on every spell its caster casts (wrong, CR 601.2c,
    /// 115.9b).
    CastTargetsDropped,
    /// The compile negates a cast trigger's target test, so it triggers on a
    /// spell that targets something else (wrong, CR 601.2c, 115.9b).
    CastTargetsNegated,
    /// The lowering drops a "turned face up" trigger's object filter, so
    /// "when this creature is turned face up" hears any permanent (wrong, CR
    /// 708.8).
    TurnedFaceUpAnyPermanent,
    /// The lowering keeps a top-level `Filter::FaceDown` conjunct on a
    /// "turned face up" trigger, so it never fires after `TurnFaceUp` clears
    /// the face-down status bit (wrong, CR 708.8).
    TurnedFaceUpKeepsFaceDown,
    /// Riot lowers as a plain "enters with a +1/+1 counter", so its
    /// controller is never asked and the creature never gains haste (wrong,
    /// CR 702.136a).
    RiotAlwaysCounter,
    /// Bloodthirst lowers as a plain "enters with N +1/+1 counters", so the
    /// counters come whether or not an opponent was dealt damage this turn
    /// (wrong, CR 702.54a).
    BloodthirstUnconditional,
    /// The compile puts a reflexive trigger although the instruction before
    /// it was not performed (wrong, CR 603.12).
    ReflexiveUnguarded,
    /// The compile puts no reflexive trigger, so "when you do" never
    /// triggers (wrong, CR 603.12).
    ReflexiveDropped,
    /// A token the effect names is named by its subtypes instead, so two
    /// legendary tokens with different names and the same subtypes share a
    /// name (wrong, CR 111.4, 704.5j).
    TokenNameFromSubtypes,
    /// A token made by a card's name alone has that name and nothing else
    /// (wrong, CR 111.11).
    NamedTokenIsANameAlone,
    /// Such a token made tapped enters untapped (wrong, CR 111.11, 614.1d).
    NamedTokenUntapped,
    /// "The life you gained (lost) this turn" reads every seat's tally
    /// summed, not the controller's own (wrong, CR 119.3).
    OwnLifeHistoryEverySeat,
    /// The searcher must take every card a search found where the text puts
    /// only one, so none goes to the second place (wrong, CR 608.2d).
    SplitFoundTakesAll,
    /// The found cards not chosen go to the graveyard, not where the text
    /// puts them (wrong, CR 608.2d).
    SplitFoundRestToGraveyard,
    /// The chosen found cards go where the others should, and the others
    /// where the chosen should (wrong, CR 608.2d).
    SplitFoundSwapped,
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
        &["only-as-a-sorcery-needs-a-main-phase-of-your-turn", "a-real-god-that-dies-is-its-owners-land-until-its-counters-are-gone"],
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
    (
        M::CastTargetsDropped,
        &["601.2c"],
        &["a-real-heroic-creature-hears-only-spells-that-target-it"],
    ),
    (
        M::CastTargetsNegated,
        &["601.2c"],
        &["a-real-heroic-creature-hears-only-spells-that-target-it"],
    ),
    (
        M::TurnedFaceUpAnyPermanent,
        &["708.8"],
        &["a-real-card-triggers-when-it-is-turned-face-up"],
    ),
    (
        M::TurnedFaceUpKeepsFaceDown,
        &["708.8"],
        &["a-real-trigger-fires-when-a-face-down-permanent-turns-face-up"],
    ),
    (
        M::RiotAlwaysCounter,
        &["702.136a"],
        &["a-real-riot-creature-enters-with-a-counter-or-haste"],
    ),
    (
        M::BloodthirstUnconditional,
        &["702.54a"],
        &[
            "a-real-bloodthirst-creature-enters-with-counters-after-an-opponent-is-damaged",
            "a-bloodthirst-creature-ignores-damage-to-its-own-controller",
            "a-bloodthirst-creature-ignores-damage-from-an-earlier-turn",
            "a-real-creature-gives-bloodthirst-to-the-other-colourless-creatures-of-its-side",
        ],
    ),
    (
        M::ReflexiveUnguarded,
        &["601.2c"],
        &[
            "a-real-reflexive-trigger-follows-only-a-done-sacrifice",
            "a-real-reflexive-trigger-follows-only-a-done-payment",
            "a-real-reflexive-trigger-follows-only-a-done-discard",
            "a-real-reflexive-trigger-follows-only-a-done-mill",
        ],
    ),
    (
        M::ReflexiveDropped,
        &["601.2c"],
        &[
            "a-real-reflexive-trigger-follows-only-a-done-sacrifice",
            "a-real-reflexive-trigger-follows-only-a-done-payment",
            "a-real-reflexive-trigger-follows-only-a-done-sacrifice-of-this",
            "a-real-reflexive-trigger-follows-only-a-done-discard",
            "a-real-reflexive-trigger-follows-a-done-token",
            "a-real-reflexive-trigger-follows-only-a-done-mill",
            "a-real-reflexive-trigger-follows-a-surveil-of-an-empty-library",
        ],
    ),
    (
        M::TokenNameFromSubtypes,
        &["111.4"],
        &["a-real-named-legendary-token-keeps-its-own-name"],
    ),
    (
        M::NamedTokenIsANameAlone,
        &["111.11"],
        &[
            "a-real-named-food-golem-token-has-its-card-abilities",
            "a-real-named-artifact-token-sacrifices-for-three-mana",
            "a-real-named-artifact-token-taxes-creature-spells",
            "a-real-named-badger-token-grows-when-it-blocks",
            "a-real-named-demon-token-takes-a-creature-or-seven-life",
            "a-real-named-faerie-token-is-made-ten-times",
            "a-real-named-land-token-enters-tapped-with-both-abilities",
            "a-real-named-legendary-angel-token-meets-the-legend-rule-with-its-copy",
            "a-real-named-weird-token-grows-with-a-noncreature-spell",
        ],
    ),
    (
        M::NamedTokenUntapped,
        &["111.11"],
        &["a-real-named-land-token-enters-tapped-with-both-abilities"],
    ),
    (
        M::OwnLifeHistoryEverySeat,
        &["119.3"],
        &[
            "a-real-end-step-if-reads-only-its-controllers-life-gain",
            "a-real-spell-counts-the-life-its-controller-gained-this-turn",
            "a-real-ability-counts-the-life-its-controller-lost-this-turn",
        ],
    ),
    (M::SplitFoundTakesAll, &["608.2d"], &["a-real-search-puts-one-found-land-onto-the-battlefield-and-the-other-into-hand"]),
    (M::SplitFoundRestToGraveyard, &["608.2d"], &["a-real-search-puts-one-found-land-onto-the-battlefield-and-the-other-into-hand"]),
    (M::SplitFoundSwapped, &["608.2d"], &["a-real-search-puts-one-found-land-onto-the-battlefield-and-the-other-into-hand", "a-real-search-that-finds-one-land-puts-it-onto-the-battlefield"]),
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
    (M::CastTargetsDropped, "gx-compile::layout::targeting"),
    (M::CastTargetsNegated, "gx-compile::layout::targeting"),
    (M::TurnedFaceUpAnyPermanent, "gx-front::lower::lanes::sb_trig"),
    (M::TurnedFaceUpKeepsFaceDown, "gx-front::lower::lanes::sb_trig"),
    (M::RiotAlwaysCounter, "gx-front::lower::mech::kw3::riot"),
    (M::BloodthirstUnconditional, "gx-front::lower::mech::kw3::bloodthirst"),
    (M::ReflexiveUnguarded, "gx-compile::routine::reflexive"),
    (M::ReflexiveDropped, "gx-compile::routine::reflexive"),
    (M::TokenNameFromSubtypes, "gx-front::lower::tokens"),
    (M::NamedTokenIsANameAlone, "gx-bench::real::tokens"),
    (M::NamedTokenUntapped, "gx-bench::real::tokens"),
    (M::OwnLifeHistoryEverySeat, "gx-front::lower::history"),
    (M::SplitFoundTakesAll, "gx-compile::routine::library"),
    (M::SplitFoundRestToGraveyard, "gx-compile::routine::library"),
    (M::SplitFoundSwapped, "gx-compile::routine::library"),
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
        M::CastTargetsDropped => "spell-targets-dropped",
        M::CastTargetsNegated => "spell-targets-negated",
        M::TurnedFaceUpAnyPermanent => "turned-face-up-any-permanent",
        M::TurnedFaceUpKeepsFaceDown => "turned-face-up-keeps-face-down",
        M::RiotAlwaysCounter => "riot-always-counter",
        M::BloodthirstUnconditional => "bloodthirst-unconditional",
        M::ReflexiveUnguarded => "reflexive-unguarded",
        M::ReflexiveDropped => "reflexive-dropped",
        M::TokenNameFromSubtypes => "token-name-from-subtypes",
        M::NamedTokenIsANameAlone => "named-token-is-a-name-alone",
        M::NamedTokenUntapped => "named-token-untapped",
        M::OwnLifeHistoryEverySeat => "own-life-history-every-seat",
        M::SplitFoundTakesAll => "split-found-takes-all",
        M::SplitFoundRestToGraveyard => "split-found-rest-to-graveyard",
        M::SplitFoundSwapped => "split-found-swapped",
    }
}
