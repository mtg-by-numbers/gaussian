// group: CostTargets + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cost_targets`: engine points for a cost
//! modifier of "spells that target <objects>" (CR 115.1, 601.2c, 601.2f). A variant
//! is a one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    CostTargets;
    /// A targeting cost modifier counts every object target of the spell, not
    /// only those that pass its filter (wrong, CR 601.2f, 113.10).
    CostTargetsFilterIgnored,
    /// A targeting cost modifier applies once however many of the spell's
    /// distinct targets pass it, also when each has the ability (wrong, CR 113.10, 118.7).
    CostTargetsCountedOnce,
    /// A cost modifier about the spell applies again for each further target
    /// that passes it (wrong, CR 601.2f).
    CostTargetsCountedEach,
    /// A modifier of spells that target its own source passes over that source (wrong, CR 201.5, 601.2f).
    CostTargetIsNeverThis,
    /// The cost a target adds is not looked at when it is offered, nor when a spell
    /// that can target nothing else is listed (wrong, CR 601.2c, 601.2f, 601.2h; #7013).
    TargetTaxUnread,
    /// A target whose added cost the engine cannot tell is payable is left out
    /// (wrong, CR 601.2c, 601.2g, 601.2h; #7013).
    TargetTaxInDoubtHides,
    /// Of the ways to pay a hybrid or Phyrexian symbol only the first is asked about when a
    /// target adds a cost (wrong, CR 601.2b, 601.2c, 601.2h; #7049).
    TargetTaxFirstWayOnly,
    /// Of the costs that a spell's targets add only the last one's is asked about
    /// (wrong, CR 601.2c, 601.2f, 601.2h; #7049).
    TargetTaxEachAlone,
    /// A spell with too many choices of targets to try is listed though one place takes only
    /// targets whose added cost cannot be paid (wrong, CR 601.2c, 601.2f, 601.2h; #7049).
    TargetTaxNoPlaceAlone,
    /// What the spell's own words take off for a target is not in the total asked about when
    /// that target adds a cost (wrong, CR 601.2c, 601.2f; #7049).
    TargetTaxOwnReductionUnread,
    /// A spell is left out though a further target it may have makes it cost less (wrong, CR
    /// 115.6, 601.2c, 601.2f; #7049).
    TargetTaxLoneTargetEases,
    /// A target that takes nothing off the cost is taken to be paid for at what the best one leaves (wrong, CR
    /// 601.2c, 601.2f, 601.2h; #7049).
    TargetWithoutReductionUnasked,
    /// A mode, an X or a way to pay a symbol is offered though no target can be paid for after it
    /// (wrong, CR 601.2b, 601.2c, 601.2h; #7049).
    TargetTaxAnnouncedUnread,
    /// The X a target needs is added to a total that holds the X announced already, so a way to pay a
    /// symbol is left out that can be paid (wrong, CR 107.3a, 601.2b, 601.2f; #7049).
    TargetTaxAnnouncedXTwice,
    /// The cost asked about with a target is the one at X = 0 also where a reduction reads the mana
    /// value that X raises, so an X or a spell is left out that can be paid (wrong, CR 202.3e,
    /// 601.2f; #7049).
    TargetTaxValueWithoutX,
    /// A spell is listed for a choice of targets in which one player is a target and another target
    /// too (wrong, CR 115.3, 601.2c, 601.2f; #7049).
    TargetTaxPlayerChosenAgain,
    /// A spell is listed for an alternative cost with an X of its own though what its only target
    /// adds cannot be paid (wrong, CR 118.9, 601.2f, 601.2h; #7049).
    TargetTaxAlternativeXUnread,
    /// Of X targets a spell needs only one is asked about when X is announced, so an X is offered whose
    /// targets add more than can be paid (wrong, CR 107.3a, 601.2c, 601.2f; #7049).
    TargetTaxOneOfX,
    /// A target is offered though what it adds leaves too little for the targets that X still asks for
    /// (wrong, CR 107.3a, 601.2c, 601.2f; #7049).
    TargetTaxLaterPicksFree,
    /// An X is offered though what the targets it allows add leaves the cost unpaid, where a target
    /// reads X (wrong, CR 107.3a, 601.2c, 601.2f, 601.2h; #7049).
    TargetTaxEachXUnread,
    /// While a mode or the way to pay a symbol is chosen, the symbols announced after it are taken to cost
    /// nothing (wrong, CR 107.4e, 601.2b, 601.2f; #7049).
    TargetTaxSymbolsToComeFree,
    /// A kicker, an entwine cost, a gift or an alternative cost is offered though what the targets add
    /// after it cannot be paid (wrong, CR 601.2b, 601.2f, 601.2h; #7049).
    TargetTaxOptionalCostUnread,
    /// A target is offered though it leaves too little for what the target of a later word adds
    /// (wrong, CR 601.2c, 601.2f, 601.2h; #7049).
    TargetTaxLaterWordUnread,
    /// Once more than one mode is chosen nothing is asked about what their targets add together
    /// (wrong, CR 601.2c, 601.2f, 700.2c; #7049).
    TargetTaxSeveralModesUnread,
    /// A further mode is asked about without what the targets of the modes chosen add, so one is
    /// offered that cannot be paid for beside them (wrong, CR 601.2b, 601.2f, 700.2a; #7049).
    TargetTaxEachModeAlone,
    /// Where no X found payable leaves what its targets add, those are offered and not a higher one that
    /// can be paid for (wrong, CR 107.3a, 601.2b, 601.2f, 601.2h; #7049).
    TargetTaxXAboveUnread,
    /// The judge's question leaves out every mana ability whose amount counts the board, so a spell
    /// is listed that they cannot pay for (wrong, CR 106.4, 601.2g, 601.2h; #7049).
    JudgeCountUnread,
    /// The judge's question takes a count of the board to stay what it is, also when paying raises
    /// it, and hides a spell that can be paid for (wrong, CR 601.2g, 605.3b; #7049).
    JudgeCountTakenToStay,
    /// A spell on the stack raises no cost, though its text does so for those that target it (wrong, CR 113.6, 601.2f).
    SpellsOnTheStackTaxNothing,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CostTargetsFilterIgnored, "cost-targets-filter-ignored"),
    (M::CostTargetsCountedOnce, "cost-targets-counted-once"),
    (M::CostTargetsCountedEach, "cost-targets-counted-each"),
    (M::CostTargetIsNeverThis, "cost-target-is-never-this"),
    (M::TargetTaxUnread, "target-tax-unread"),
    (M::TargetTaxInDoubtHides, "target-tax-in-doubt-hides"),
    (M::TargetTaxFirstWayOnly, "target-tax-first-way-only"),
    (M::TargetTaxEachAlone, "target-tax-each-alone"),
    (M::TargetTaxNoPlaceAlone, "target-tax-no-place-alone"),
    (M::TargetTaxOwnReductionUnread, "target-tax-own-reduction-unread"),
    (M::TargetTaxLoneTargetEases, "target-tax-lone-target-eases"),
    (M::TargetWithoutReductionUnasked, "target-without-reduction-unasked"),
    (M::TargetTaxAnnouncedUnread, "target-tax-announced-unread"),
    (M::TargetTaxAnnouncedXTwice, "target-tax-announced-x-twice"),
    (M::TargetTaxValueWithoutX, "target-tax-value-without-x"),
    (M::TargetTaxPlayerChosenAgain, "target-tax-player-chosen-again"),
    (M::TargetTaxAlternativeXUnread, "target-tax-alternative-x-unread"),
    (M::TargetTaxOneOfX, "target-tax-one-of-x"),
    (M::TargetTaxLaterPicksFree, "target-tax-later-picks-free"),
    (M::TargetTaxEachXUnread, "target-tax-each-x-unread"),
    (M::TargetTaxSymbolsToComeFree, "target-tax-symbols-to-come-free"),
    (M::TargetTaxOptionalCostUnread, "target-tax-optional-cost-unread"),
    (M::TargetTaxLaterWordUnread, "target-tax-later-word-unread"),
    (M::TargetTaxSeveralModesUnread, "target-tax-several-modes-unread"),
    (M::TargetTaxEachModeAlone, "target-tax-each-mode-alone"),
    (M::TargetTaxXAboveUnread, "target-tax-x-above-unread"),
    (M::JudgeCountUnread, "judge-count-unread"),
    (M::JudgeCountTakenToStay, "judge-count-taken-to-stay"),
    (M::SpellsOnTheStackTaxNothing, "spells-on-the-stack-tax-nothing"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CostTargetsFilterIgnored,
        &["601.2f"],
        &[
            "a-real-spell-an-opponent-casts-at-a-flying-creature-costs-two-more",
            "a-real-sorcerys-tax-is-on-its-own-targeting-alone",
        ],
    ),
    (
        M::CostTargetsCountedOnce,
        &["601.2f"],
        &[
            "a-real-spell-at-two-flying-creatures-costs-two-more-for-each",
            "a-real-tax-on-the-spell-and-one-each-target-has-add-up-by-their-own-count",
        ],
    ),
    (
        M::CostTargetsCountedEach,
        &["601.2f"],
        &[
            "a-real-tax-on-the-spell-is-paid-once-for-two-targets-and-the-second-stays-offered",
            "a-real-tax-on-the-spell-is-paid-once-to-each-of-two-players-who-have-it",
            "a-real-tax-on-the-spell-and-one-each-target-has-add-up-by-their-own-count",
            "a-real-tax-on-spells-at-commanders-is-paid-once-for-two-of-them",
            "a-real-reduction-of-the-spell-is-taken-once-for-two-creature-targets",
            "a-real-spell-with-two-targets-is-castable-when-the-tax-on-the-spell-can-be-paid-once",
        ],
    ),
    (
        M::CostTargetIsNeverThis,
        &["601.2f"],
        &[
            "a-real-creature-makes-only-a-spell-that-targets-itself-cheaper",
            "a-real-creature-makes-an-opponents-spell-that-targets-itself-cost-two-more",
            "a-real-tax-stays-what-it-was-as-the-spell-was-cast-when-its-target-changes",
            "a-real-sorcery-on-the-stack-taxes-spells-that-target-it",
        ],
    ),
    (
        M::TargetTaxUnread,
        &["601.2f"],
        &[
            "a-real-target-of-the-second-of-two-modes-is-not-offered-when-the-cost-it-adds-cannot-be-paid",
            "a-real-target-whose-added-cost-cannot-be-paid-is-not-offered",
            "a-real-spell-whose-only-target-adds-a-cost-that-cannot-be-paid-is-not-castable",
            "a-real-spell-whose-second-target-adds-a-cost-that-cannot-be-paid-is-not-castable",
            "a-real-target-whose-added-cost-is-past-convoke-is-not-offered",
            "an-up-to-target-whose-added-cost-cannot-be-paid-is-left-unchosen",
            "a-real-second-target-is-not-offered-once-the-first-took-the-mana-for-its-cost",
            "a-real-hybrid-spell-whose-only-target-adds-a-cost-that-cannot-be-paid-is-not-castable",
            "a-real-spell-is-not-castable-when-life-cannot-pay-the-cost-its-only-target-adds",
            "a-real-modal-spell-is-not-castable-when-no-mode-has-a-target-that-can-be-paid-for",
            "a-real-spell-whose-target-depends-on-x-is-not-castable-when-that-x-and-its-target-cost-too-much",
            "a-real-spell-is-not-castable-when-its-second-target-must-be-another-that-adds-a-cost",
            "a-real-spell-whose-only-target-adds-a-cost-is-not-castable-beside-a-source-with-a-condition",
            "a-real-spell-whose-only-target-adds-a-cost-is-not-castable-beside-a-creature-that-counts-the-hand",
            "a-real-spell-with-six-targets-is-not-castable-when-the-two-that-must-add-a-cost-cost-too-much",
            "a-real-spell-with-two-targets-is-not-castable-when-the-tax-on-the-spell-cannot-be-paid-once",
            "a-real-spell-is-not-castable-when-only-a-sorcery-speed-mana-ability-pays-for-its-only-target",
            "a-real-spell-that-costs-less-for-a-tapped-target-is-not-castable-at-an-untapped-one-that-adds-a-cost",
            "a-real-spell-that-costs-less-for-a-tapped-target-is-not-offered-an-untapped-one-that-adds-a-cost",
            "a-real-spell-that-pays-for-its-mode-is-not-castable-when-the-target-of-that-mode-adds-too-much",
            "a-real-spell-made-cheaper-for-its-target-is-not-castable-when-that-target-adds-more-than-can-be-paid",
            "a-real-target-that-adds-more-than-a-reduction-takes-off-is-not-offered",
            "a-real-flashback-cast-is-not-offered-when-its-only-target-adds-a-cost-that-cannot-be-paid",
            "a-real-spell-cast-for-free-is-not-castable-when-the-cost-its-only-target-adds-cannot-be-paid",
            "a-real-spell-with-an-alternative-cost-is-not-castable-when-its-only-target-adds-too-much-to-either-cost",
        ],
    ),
    (
        M::TargetTaxInDoubtHides,
        &["601.2f"],
        &["a-real-target-whose-added-cost-a-tapped-for-mana-trigger-pays-is-offered"],
    ),
    (
        M::TargetTaxFirstWayOnly,
        &["601.2f"],
        &[
            "a-real-hybrid-spell-whose-only-target-adds-a-cost-is-castable-with-the-other-colour",
            "a-real-spell-whose-only-target-adds-a-cost-is-castable-when-life-pays-the-rest",
        ],
    ),
    (
        M::TargetTaxEachAlone,
        &["601.2f"],
        &[
            "a-real-spell-is-not-castable-when-two-targets-add-more-together-than-can-be-paid",
            "a-real-spell-with-six-targets-is-not-castable-when-the-two-that-must-add-a-cost-cost-too-much",
        ],
    ),
    (
        M::TargetTaxNoPlaceAlone,
        &["601.2f"],
        &[
            "a-real-spell-with-six-targets-is-not-castable-when-every-target-alone-adds-more-than-can-be-paid",
        ],
    ),
    (
        M::TargetTaxOwnReductionUnread,
        &["601.2f"],
        &["a-real-spell-that-costs-less-for-a-tapped-target-is-castable-at-one-that-adds-a-cost"],
    ),
    (
        M::TargetWithoutReductionUnasked,
        &["601.2f"],
        &["a-real-spell-is-not-castable-when-each-target-is-taxed-or-takes-nothing-off"],
    ),
    (
        M::TargetTaxLoneTargetEases,
        &["601.2f"],
        &["a-real-spell-is-castable-when-a-further-target-makes-up-for-what-the-first-adds"],
    ),
    (
        M::TargetTaxAnnouncedUnread,
        &["601.2f"],
        &[
            "a-real-mode-whose-only-target-adds-a-cost-that-cannot-be-paid-is-not-offered",
            "a-real-mode-with-a-cost-is-not-offered-when-its-only-target-adds-more-than-can-be-paid",
            "a-real-symbol-is-not-offered-as-mana-that-the-cost-its-only-target-adds-needs",
            "a-real-x-is-offered-only-as-high-as-leaves-the-cost-its-only-target-adds",
        ],
    ),
    (
        M::TargetTaxAnnouncedXTwice,
        &["601.2f"],
        &["a-real-symbol-is-offered-as-mana-when-the-x-announced-before-it-is-in-the-total"],
    ),
    (
        M::TargetTaxValueWithoutX,
        &["601.2f"],
        &[
            "a-real-x-is-offered-when-the-mana-value-it-makes-lowers-the-cost-of-the-taxed-target",
            "a-real-spell-is-castable-when-the-x-its-taxed-target-needs-lowers-the-cost-by-its-mana-value",
        ],
    ),
    (
        M::TargetTaxPlayerChosenAgain,
        &["601.2f"],
        &[
            "a-real-spell-with-three-other-targets-is-not-castable-when-the-third-can-only-be-a-taxed-creature",
        ],
    ),
    (
        M::TargetTaxAlternativeXUnread,
        &["601.2f"],
        &[
            "a-real-spell-is-not-castable-for-a-card-from-hand-when-what-its-target-adds-is-more-than-the-lands-make",
        ],
    ),
    (
        M::TargetTaxOneOfX,
        &["601.2f"],
        &[
            "a-real-x-target-spell-offers-no-x-whose-targets-add-more-than-can-be-paid",
            "a-real-mode-with-x-targets-offers-no-x-whose-targets-add-more-than-can-be-paid",
        ],
    ),
    (
        M::TargetTaxLaterPicksFree,
        &["601.2f"],
        &[
            "a-real-x-target-spell-leaves-out-a-target-that-leaves-too-little-for-the-next",
        ],
    ),
    (
        M::TargetTaxEachXUnread,
        &["601.2f"],
        &[
            "a-real-x-whose-only-target-adds-too-much-is-not-offered-though-a-higher-x-is",
            "a-real-x-that-bounds-its-target-is-offered-only-as-high-as-leaves-what-the-target-adds",
        ],
    ),
    (
        M::TargetTaxSymbolsToComeFree,
        &["601.2f"],
        &[
            "a-real-symbol-of-two-mana-or-a-colour-is-not-offered-as-two-when-the-rest-and-the-target-need-them",
            "a-real-mode-whose-target-leaves-too-little-for-a-symbol-still-to-be-announced-is-not-offered",
        ],
    ),
    (
        M::TargetTaxOptionalCostUnread,
        &["601.2f"],
        &[
            "a-real-kicker-that-leaves-too-little-for-what-the-only-target-adds-is-not-offered",
            "a-real-entwine-cost-that-leaves-too-little-for-what-the-only-target-adds-is-not-offered",
            "a-real-gift-whose-only-target-adds-more-than-can-be-paid-is-not-offered",
            "a-real-mana-cost-that-cannot-be-paid-with-what-the-only-target-adds-is-not-offered-beside-another-cost",
        ],
    ),
    (
        M::TargetTaxLaterWordUnread,
        &["601.2f"],
        &["a-real-first-target-that-leaves-too-little-for-the-second-word-is-not-offered"],
    ),
    (
        M::TargetTaxSeveralModesUnread,
        &["601.2f"],
        &["a-real-target-of-one-mode-that-leaves-too-little-for-that-of-another-is-not-offered"],
    ),
    (
        M::TargetTaxXAboveUnread,
        &["601.2f"],
        &["a-real-x-is-offered-that-two-discards-pay-for-where-each-lower-one-costs-too-much"],
    ),
    (
        M::TargetTaxEachModeAlone,
        &["601.2f"],
        &["a-real-second-mode-is-not-offered-when-its-target-and-that-of-the-first-add-too-much"],
    ),
    (
        M::JudgeCountUnread,
        &["601.2f"],
        &[
            "a-real-spell-is-not-castable-when-a-land-that-counts-lands-makes-too-little-for-its-only-target",
            "a-real-spell-is-not-castable-when-a-source-that-counts-its-new-counter-makes-too-little",
            "a-real-spell-is-not-castable-when-a-source-with-no-counter-makes-too-little-for-its-only-target",
            "a-real-spell-is-not-castable-when-a-source-with-no-counter-stands-beside-one-given-up-for-mana",
        ],
    ),
    (
        M::JudgeCountTakenToStay,
        &["601.2f"],
        &["a-real-spell-is-castable-when-a-sacrifice-for-mana-raises-the-count-of-another-source"],
    ),
    (
        M::SpellsOnTheStackTaxNothing,
        &["601.2f"],
        &["a-real-sorcery-on-the-stack-taxes-spells-that-target-it"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CostTargetsFilterIgnored, "gx-core::control::cast::costmods"),
    (M::CostTargetsCountedOnce, "gx-core::control::cast::costmods"),
    (M::CostTargetsCountedEach, "gx-core::control::cast::costmods"),
    (M::CostTargetIsNeverThis, "gx-core::control::cast::costmods::targeting"),
    (M::TargetTaxUnread, "gx-core::control::cast::costmods"),
    (M::TargetTaxInDoubtHides, "gx-core::control::cast::costmods"),
    (M::TargetTaxFirstWayOnly, "gx-core::control::cast::costmods"),
    (M::TargetTaxEachAlone, "gx-core::control::cast::costmods"),
    (M::TargetTaxNoPlaceAlone, "gx-core::control::cast::costmods"),
    (M::TargetTaxOwnReductionUnread, "gx-core::control::cast::costmods"),
    (M::TargetTaxLoneTargetEases, "gx-core::control::cast::costmods"),
    (M::TargetWithoutReductionUnasked, "gx-core::control::cast::costmods"),
    (M::TargetTaxAnnouncedUnread, "gx-core::control::cast::costmods"),
    (M::TargetTaxAnnouncedXTwice, "gx-core::control::cast::costmods"),
    (M::TargetTaxValueWithoutX, "gx-core::control::cast::costmods"),
    (M::TargetTaxPlayerChosenAgain, "gx-core::control::cast::costmods"),
    (M::TargetTaxAlternativeXUnread, "gx-core::control::cast::costmods"),
    (M::TargetTaxOneOfX, "gx-core::control::cast::costmods"),
    (M::TargetTaxLaterPicksFree, "gx-core::control::cast::costmods"),
    (M::TargetTaxEachXUnread, "gx-core::control::cast::costmods"),
    (M::TargetTaxSymbolsToComeFree, "gx-core::control::cast::costmods"),
    (M::TargetTaxOptionalCostUnread, "gx-core::control::cast::costmods"),
    (M::TargetTaxLaterWordUnread, "gx-core::control::cast::costmods"),
    (M::TargetTaxSeveralModesUnread, "gx-core::control::cast::costmods"),
    (M::TargetTaxEachModeAlone, "gx-core::control::cast::costmods"),
    (M::TargetTaxXAboveUnread, "gx-core::control::cast::costmods"),
    (M::JudgeCountUnread, "gx-core::control::activate::question"),
    (M::JudgeCountTakenToStay, "gx-core::control::activate::question"),
    (M::SpellsOnTheStackTaxNothing, "gx-core::control::cast::costmods"),
];
