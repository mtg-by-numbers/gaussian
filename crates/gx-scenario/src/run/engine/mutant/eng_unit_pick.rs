// group: EngUnitPick + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_unit_pick`: the engine points for the
//! colours a mana ability's question lists while a cost is being paid (CR
//! 601.2g, 605.3a, 106.1b; #6840). Compiled in a debug build only.

group! {
    EngUnitPick;
    /// The question for one unit lists every colour, also those after which the
    /// cost cannot be paid (wrong, CR 601.2g, 605.3a).
    UnitPickListsEveryColour,
    /// The question drops a colour the judge has no answer for, though a way to pay
    /// is left after it (wrong, CR 601.2g, 605.3a).
    UnitPickInDoubtHides,
    /// The judge's question leaves out a source that taps other permanents, so
    /// a colour goes after which the board still pays (wrong, CR 118.3, 601.2g).
    JudgeTappingSourceLeftOut,
    /// The judge's question says nothing of a source that is off now and works
    /// once what stops it is given up, so its colours go (wrong, CR 601.2g, 605.3a).
    JudgeOffStaysOff,
    /// The judge's question holds a delve spell whose caster has an empty graveyard as one
    /// without delve, so a colour goes that a card given up for mana helps to pay for
    /// (wrong, CR 702.66a, 601.2g, 601.2h).
    JudgeDelveNeedsACardNow,
    /// A mana ability that is activated only as an instant can be activated while paying, and
    /// the judge's question counts it (wrong, CR 602.5e, 601.2g).
    InstantOnlyPays,
    /// The judge's question leaves the life owed for a symbol announced as life to a mana
    /// ability, so colours stay that no payment follows (wrong, CR 107.4f, 119.4).
    JudgeSymbolLifeForgotten,
    /// The mana cost of a mana ability takes the restricted mana the spell being cast
    /// takes, so a colour goes that mana for abilities makes room for (wrong, CR 106.6).
    JudgeFeeAdmitsAsTheSpell,
    /// The judge's question forgets that a mana ability can be activated before its source
    /// is given up for the mana it costs, so a colour goes (wrong, CR 605.3a, 113.7a).
    JudgeFedSourceForgotten,
    /// The judge's question holds a mana ability only its mana cost limits as one to use
    /// once, so a colour goes that a second use pays for (wrong, CR 602.2b, 605.3a).
    JudgeEndlessSourceOnce,
    /// The judge's question waits for a card that is exiled instead of going to the graveyard, so
    /// colours stay that delve cannot finish (wrong, CR 614.1a, 702.66a).
    JudgeDelveAwaitsWhatIsExiled,
    /// The judge's question lets no cost take a card a mana ability puts into the
    /// graveyard, so a colour goes that such a card pays for (wrong, CR 601.2g, 605.3a).
    JudgeFallenCardUnused,
    /// The judge's question holds a forage as the exile of cards alone, so a colour goes
    /// that a Food pays for (wrong, CR 701.61a, 601.2g).
    JudgeForageWithoutFood,
    /// The judge counts a melded permanent given up for mana as one card in the graveyard, so a
    /// colour goes that its second card pays for (wrong, CR 713.8, 601.2g).
    JudgePileIsOneCard,
    /// The judge lets a mana ability exile the card the play's own cost gives up, so colours stay
    /// listed that nobody can finish (wrong, CR 601.2g, 601.2h).
    JudgeOwnCostFeedsMana,
    /// The judge takes "a card" and "another card" of the graveyard for a kind of card, so it does not
    /// know whether one given up for mana serves, and dead colours stay (wrong, CR 108.2, 702.138a).
    JudgeAnyCardIsAKind,
    /// The judge tries each colour of a source as an ability of its own, runs out of steps, and an
    /// attack that can be paid for is not offered (wrong, CR 106.1b, 605.3a).
    JudgeColourRowsApart,
    /// The judge takes "activate only if you control an artifact" for a condition that paying could
    /// fulfil, so it does not know, and dead colours stay (wrong, CR 602.5b, 601.2g).
    JudgeLostConditionCouldReturn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::UnitPickListsEveryColour, "unit-pick-lists-every-colour"),
    (M::UnitPickInDoubtHides, "unit-pick-in-doubt-hides"),
    (M::JudgeTappingSourceLeftOut, "judge-tapping-source-left-out"),
    (M::JudgeOffStaysOff, "judge-off-stays-off"),
    (M::JudgeDelveNeedsACardNow, "judge-delve-needs-a-card-now"),
    (M::InstantOnlyPays, "instant-only-pays"),
    (M::JudgeSymbolLifeForgotten, "judge-symbol-life-forgotten"),
    (M::JudgeFeeAdmitsAsTheSpell, "judge-fee-admits-as-the-spell"),
    (M::JudgeFedSourceForgotten, "judge-fed-source-forgotten"),
    (M::JudgeEndlessSourceOnce, "judge-endless-source-once"),
    (M::JudgeDelveAwaitsWhatIsExiled, "judge-delve-awaits-what-is-exiled"),
    (M::JudgeFallenCardUnused, "judge-fallen-card-unused"),
    (M::JudgeForageWithoutFood, "judge-forage-without-food"),
    (M::JudgePileIsOneCard, "judge-pile-is-one-card"),
    (M::JudgeOwnCostFeedsMana, "judge-own-cost-feeds-mana"),
    (M::JudgeAnyCardIsAKind, "judge-any-card-is-a-kind"),
    (M::JudgeColourRowsApart, "judge-colour-rows-apart"),
    (M::JudgeLostConditionCouldReturn, "judge-lost-condition-could-return"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UnitPickListsEveryColour,
        &["601.2g", "605.3a"],
        &[
            "each-mana-of-any-colour-lists-only-the-colours-the-payment-can-still-use",
            "each-mana-of-any-colour-lists-only-the-usable-colours-beside-a-source-with-no-graveyard-left",
            "each-mana-of-any-colour-lists-only-the-usable-colours-beside-a-source-that-costs-mana",
            "each-mana-of-any-colour-lists-only-the-colours-that-pay-or-turn-into-the-mana-owed",
            "each-mana-of-any-colour-lists-only-the-colours-a-source-used-once-a-turn-leaves",
            "each-mana-of-any-colour-lists-only-the-usable-colours-beside-a-source-that-cannot-forage",
        ],
    ),
    (
        M::UnitPickInDoubtHides,
        &["601.2g", "605.3a"],
        &[
            "a-mana-of-any-colour-stays-listed-while-what-stops-the-other-source-can-be-given-up",
            "each-mana-of-any-colour-stays-listed-while-a-tapped-for-mana-trigger-can-pay",
        ],
    ),
    (
        M::JudgeTappingSourceLeftOut,
        &["118.3", "601.2g"],
        &["a-mana-of-any-colour-stays-listed-while-two-creatures-can-be-tapped-for-the-colour-owed"],
    ),
    (
        M::JudgeOffStaysOff,
        &["601.2g", "605.3a"],
        &["a-mana-of-any-colour-stays-listed-while-what-stops-the-other-source-can-be-given-up"],
    ),
    (
        M::JudgeDelveNeedsACardNow,
        &["601.2g", "605.3a"],
        &[
            "a-mana-of-any-colour-stays-listed-while-delve-can-exile-what-is-given-up-for-mana",
            "each-mana-of-any-colour-stays-listed-while-delve-can-exile-the-first-card-of-an-empty-graveyard",
            "a-target-that-adds-a-cost-is-offered-while-delve-can-exile-what-is-given-up-for-mana",
            "a-spell-whose-only-target-adds-a-cost-is-castable-while-delve-can-exile-what-is-given-up-for-mana",
        ],
    ),
    (
        M::InstantOnlyPays,
        &["602.5e", "601.2g", "605.3a"],
        &[
            "each-mana-of-any-colour-lists-only-the-colours-that-pay-without-an-ability-used-only-as-an-instant",
            "a-real-glass-cat-makes-mana-only-with-priority",
            "a-real-glass-jewel-makes-mana-only-with-priority",
        ],
    ),
    (
        M::JudgeSymbolLifeForgotten,
        &["107.4f", "601.2g"],
        &["each-mana-of-any-colour-lists-only-the-colours-the-life-owed-for-a-symbol-leaves"],
    ),
    (
        M::JudgeFeeAdmitsAsTheSpell,
        &["106.6", "601.2g"],
        &["a-mana-of-any-colour-stays-listed-while-mana-for-abilities-only-pays-another-source"],
    ),
    (
        M::JudgeFedSourceForgotten,
        &["601.2g", "605.3a"],
        &["a-mana-of-any-colour-stays-listed-while-a-source-can-be-given-up-for-the-mana-it-costs"],
    ),
    (
        M::JudgeEndlessSourceOnce,
        &["602.2b", "605.3a"],
        &["each-mana-of-any-colour-stays-listed-beside-a-source-only-its-mana-cost-limits"],
    ),
    (
        M::JudgeDelveAwaitsWhatIsExiled,
        &["601.2g", "605.3a"],
        &["each-mana-of-any-colour-lists-only-black-while-delve-waits-for-cards-that-are-exiled-instead"],
    ),
    (
        M::JudgeFallenCardUnused,
        &["601.2g", "605.3a"],
        &[
            "a-mana-of-any-colour-stays-listed-while-a-sacrifice-can-fill-the-graveyard-another-source-needs",
            "a-forage-lists-every-colour-while-a-card-given-up-for-mana-is-exiled-for-the-escape",
        ],
    ),
    (
        M::JudgeForageWithoutFood,
        &["601.2g", "605.3a"],
        &["each-mana-of-any-colour-stays-listed-beside-a-source-that-can-forage-with-a-food"],
    ),
    (
        M::JudgePileIsOneCard,
        &["601.2g", "713.8"],
        &[
            "a-mana-of-any-colour-stays-listed-while-a-melded-permanent-given-up-is-two-cards",
            "a-mana-of-any-colour-stays-listed-while-a-melded-permanent-is-two-cards-beside-a-discard",
        ],
    ),
    (
        M::JudgeOwnCostFeedsMana,
        &["601.2g", "605.3a"],
        &["a-forage-lists-only-blue-while-the-artifact-given-up-for-the-ability-comes-too-late"],
    ),
    (
        M::JudgeAnyCardIsAKind,
        &["601.2g", "605.3a"],
        &["a-forage-lists-only-red-while-an-escape-and-another-source-want-the-cards-left"],
    ),
    (
        M::JudgeColourRowsApart,
        &["605.3a"],
        &["an-attack-is-offered-beside-many-sources-of-any-colour"],
    ),
    (
        M::JudgeLostConditionCouldReturn,
        &["601.2f"],
        &["a-land-that-asks-for-five-lands-adds-nothing-beside-a-creature-given-up-for-mana"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UnitPickListsEveryColour, "gx-core::control::activate::unit_pick"),
    (M::UnitPickInDoubtHides, "gx-core::control::activate::unit_pick"),
    (M::JudgeTappingSourceLeftOut, "gx-core::control::activate::question"),
    (M::JudgeOffStaysOff, "gx-core::control::question"),
    (M::JudgeDelveNeedsACardNow, "gx-core::control::question"),
    (M::InstantOnlyPays, "gx-core::control::activate::costs"),
    (M::JudgeSymbolLifeForgotten, "gx-core::control::cast::question"),
    (M::JudgeFeeAdmitsAsTheSpell, "gx-core::control::activate::question"),
    (M::JudgeFedSourceForgotten, "gx-core::control::question"),
    (M::JudgeEndlessSourceOnce, "gx-core::control::activate::question"),
    (M::JudgeDelveAwaitsWhatIsExiled, "gx-core::control::question"),
    (M::JudgeFallenCardUnused, "gx-core::control::question"),
    (M::JudgeForageWithoutFood, "gx-core::control::activate::question"),
    (M::JudgePileIsOneCard, "gx-core::control::question"),
    (M::JudgeOwnCostFeedsMana, "gx-core::control::question"),
    (M::JudgeAnyCardIsAKind, "gx-core::control::question"),
    (M::JudgeColourRowsApart, "gx-core::control::activate::question"),
    (M::JudgeLostConditionCouldReturn, "gx-core::control::activate::costs::requires"),
];
