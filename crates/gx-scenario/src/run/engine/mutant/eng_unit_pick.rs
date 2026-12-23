// group: EngUnitPick + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_unit_pick`: the engine points for the
//! colours a mana ability's question lists while a cost is being paid (CR
//! 601.2g, 605.3a, 106.1b; #6840). Compiled in a debug build only.

group! {
    EngUnitPick;
    /// The question for one unit lists every colour, also those after which the
    /// cost cannot be paid (wrong, CR 601.2g, 605.3a).
    UnitPickListsEveryColour,
    /// The question drops a colour the judge has no answer for, though a source
    /// that costs mana pays after it (wrong, CR 601.2g, 605.3a).
    UnitPickInDoubtHides,
    /// The judge's question leaves out a source that taps other permanents, so
    /// a colour goes after which the board still pays (wrong, CR 118.3, 601.2g).
    JudgeTappingSourceLeftOut,
    /// The judge's question says nothing of a source that is off now and works
    /// once what stops it is given up, so its colours go (wrong, CR 601.2g, 605.3a).
    JudgeOffStaysOff,
    /// The judge's question leaves the life owed for a symbol announced as life to a mana
    /// ability, so colours stay that no payment follows (wrong, CR 107.4f, 119.4).
    JudgeSymbolLifeForgotten,
    /// The judge's question holds a delve spell whose caster has an empty graveyard as one
    /// without delve, so a colour goes that a card given up for mana helps to pay for
    /// (wrong, CR 702.66a, 601.2g, 601.2h).
    JudgeDelveNeedsACardNow,
    /// The judge's question counts a mana ability that is activated only as an instant (wrong, CR
    /// 602.5e, 601.2g).
    JudgeInstantOnlyPays,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::UnitPickListsEveryColour, "unit-pick-lists-every-colour"),
    (M::UnitPickInDoubtHides, "unit-pick-in-doubt-hides"),
    (M::JudgeTappingSourceLeftOut, "judge-tapping-source-left-out"),
    (M::JudgeOffStaysOff, "judge-off-stays-off"),
    (M::JudgeSymbolLifeForgotten, "judge-symbol-life-forgotten"),
    (M::JudgeDelveNeedsACardNow, "judge-delve-needs-a-card-now"),
    (M::JudgeInstantOnlyPays, "judge-instant-only-pays"),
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
        ],
    ),
    (
        M::UnitPickInDoubtHides,
        &["601.2g", "605.3a"],
        &[
            "a-mana-of-any-colour-stays-listed-beside-a-source-that-costs-mana",
            "a-mana-of-any-colour-stays-listed-while-a-sacrifice-can-fill-the-graveyard-another-source-needs",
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
        M::JudgeSymbolLifeForgotten,
        &["107.4f", "601.2g"],
        &["each-mana-of-any-colour-lists-only-the-colours-the-life-owed-for-a-symbol-leaves"],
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
        M::JudgeInstantOnlyPays,
        &["602.5e", "601.2g"],
        &["each-mana-of-any-colour-lists-only-the-colours-that-pay-without-an-ability-used-only-as-an-instant"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UnitPickListsEveryColour, "gx-core::control::activate::unit_pick"),
    (M::UnitPickInDoubtHides, "gx-core::control::activate::unit_pick"),
    (M::JudgeTappingSourceLeftOut, "gx-core::control::activate::question"),
    (M::JudgeOffStaysOff, "gx-core::control::question"),
    (M::JudgeSymbolLifeForgotten, "gx-core::control::cast::question"),
    (M::JudgeDelveNeedsACardNow, "gx-core::control::question"),
    (M::JudgeInstantOnlyPays, "gx-core::control::activate::question"),
];
