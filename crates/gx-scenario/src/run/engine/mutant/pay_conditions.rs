// group: PayConditions + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::pay_conditions`: wrong engines for the conditions that a
//! payment can change or cannot (CR 611.3a, 601.2g). Each engine point is a cold test, compiled in a
//! debug build only.

group! {
    PayConditions;
    /// A tap, or life paid for mana, is taken to change no condition: a source that it turns on is not
    /// counted, and a colour that is a way to pay is not listed (wrong, CR 601.2g, 611.3a).
    NoConditionChanges,
    /// Any condition is taken to change with a tap, so a spell that nothing pays for is offered
    /// (wrong, CR 601.2h, 611.3a).
    AnyConditionInDoubt,
    /// A mana ability that is off for a condition no payment touches is taken to come on with a tap, so
    /// a spell that nothing pays for is offered (wrong, CR 602.5b, 106.7).
    OffAbilityInDoubt,
    /// A tap is taken to start or end an attack, which an effect on attacking creatures reads (wrong,
    /// CR 506.4, 611.3a).
    AttackInDoubt,
    /// A tap is taken to attach or detach what a condition reads (wrong, CR 301.5, 611.3a).
    AttachmentInDoubt,
    /// A condition on a permanent that is given up for mana is taken to stay met: a spell that
    /// can be paid for is not offered (wrong, CR 601.2g, 611.3a).
    GivenUpTakenToStay,
    /// The spell being cast is taken to be a card in the hand still while it is paid for, so a condition
    /// on the hand is in doubt, and a spell or a target that nothing pays for is offered (wrong, CR
    /// 601.2a, 611.3a).
    HandInDoubt,
    /// A card that leaves a graveyard or a hand for mana is taken to change what counts permanents, so a
    /// spell that nothing pays for is offered (wrong, CR 400.7, 601.2g, 611.3a).
    MoveFeltInAnyZone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NoConditionChanges, "judge-no-condition-changes"),
    (M::AnyConditionInDoubt, "judge-any-condition-in-doubt"),
    (M::OffAbilityInDoubt, "judge-off-ability-in-doubt"),
    (M::AttackInDoubt, "judge-attack-in-doubt"),
    (M::AttachmentInDoubt, "judge-attachment-in-doubt"),
    (M::GivenUpTakenToStay, "judge-given-up-taken-to-stay"),
    (M::HandInDoubt, "judge-hand-in-doubt"),
    (M::MoveFeltInAnyZone, "judge-move-felt-in-any-zone"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NoConditionChanges,
        &["601.2g", "611.3a"],
        &[
            "a-colour-stays-listed-while-a-tap-can-give-another-source-its-haste-back",
            "a-colour-stays-listed-while-life-paid-can-give-another-source-its-haste-back",
        ],
    ),
    (
        M::AnyConditionInDoubt,
        &["601.2f", "611.3a"],
        &[
            "a-real-spell-is-not-castable-when-only-taxed-creatures-are-there-and-one-gives-the-others-size-by-a-condition-on-permanents",
            "a-real-spell-is-not-castable-when-only-taxed-creatures-are-there-and-one-gives-the-others-size-by-a-condition-on-a-graveyard",
        ],
    ),
    (M::OffAbilityInDoubt, &["601.2f", "106.7"], &["a-real-spell-is-not-castable-beside-mana-abilities-that-stay-off"]),
    (M::AttackInDoubt, &["601.2f", "611.3a"], &["a-real-spell-is-not-castable-beside-an-effect-on-attacking-creatures"]),
    (M::AttachmentInDoubt, &["601.2f", "611.3a"], &["a-real-spell-is-not-castable-beside-a-creature-with-a-condition-on-being-equipped"]),
    (M::GivenUpTakenToStay, &["601.2g", "611.3a"], &["a-real-spell-is-castable-when-a-creature-given-up-for-mana-turns-another-mana-ability-on"]),
    (
        M::HandInDoubt,
        &["601.2f"],
        &[
            "a-real-spell-is-not-castable-beside-a-creature-that-is-stronger-with-an-empty-hand",
            "a-real-target-that-adds-too-much-is-not-offered-beside-a-creature-that-reads-the-hand",
        ],
    ),
    (
        M::MoveFeltInAnyZone,
        &["601.2f", "611.3a"],
        &["a-real-spell-is-not-castable-when-a-card-exiled-for-mana-is-not-what-gives-the-creatures-of-an-opponent-size"],
    ),
];

/// The module of each engine point.
pub const HOMES: &[(M, &str)] = &[
    (M::NoConditionChanges, "gx-core::control::question"),
    (M::AnyConditionInDoubt, "gx-core::control::question"),
    (M::OffAbilityInDoubt, "gx-core::control::question"),
    (M::AttackInDoubt, "gx-core::control::question"),
    (M::AttachmentInDoubt, "gx-core::control::question"),
    (M::GivenUpTakenToStay, "gx-core::control::question"),
    (M::HandInDoubt, "gx-core::control::question"),
    (M::MoveFeltInAnyZone, "gx-core::control::question"),
];
