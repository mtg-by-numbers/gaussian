// group: MayImpossible + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::may_impossible`: the engine points for a "you may" that nobody is asked because
//! it can't be done (`gx-core::exec::choice`; CR 608.2d): a hidden card with no legal
//! target, and a life gain of a player who can't gain life. Each is a cold wrong branch behind
//! `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"), compiled in a debug build only.

group! {
    MayImpossible;
    /// "You may play the exiled card" is asked although the card cannot be cast (wrong, CR 608.2d).
    MayHiddenUncastableAsked,
    /// "You may gain life" is asked of a player who can't gain life, and "if you do" follows (wrong, CR 118.12, 119.7).
    StoppedGainOffered,
    /// A creature that can't be turned face up offers the action to do so (wrong, CR 101.2, 116.2b).
    BarredTurnUpOffered,
    /// An effect's "turn it face up" says it can of a permanent that can't be turned face up (wrong, CR 101.2).
    TurnUpEffectIgnoresCant,
    /// An optional put onto the battlefield is still offered while an effect forbids the card to enter (wrong, CR 608.2d, 101.2, 614.17).
    BarredPutOffered,
    /// A separate choose-then-put instruction narrows away cards that cannot enter instead of letting them be chosen (wrong, CR 608.2c, 101.3, 609.3).
    UnmarkedPickNarrowed,
    /// A creature that can't have counters put on it is still offered for a counter pick (wrong, CR 608.2d, 101.2, 614.17b).
    CantHaveCountersOffered,
    /// A counter-pick scan ignores other uses of the chosen object and prunes candidates even with a second effect (wrong, CR 608.2c, 608.2d, 614.17b).
    CountersScanIgnoresOtherUses,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MayHiddenUncastableAsked, "may-hidden-uncastable-asked"),
    (M::StoppedGainOffered, "stopped-gain-offered"),
    (M::BarredTurnUpOffered, "barred-turn-up-offered"),
    (M::TurnUpEffectIgnoresCant, "turn-up-effect-ignores-cant"),
    (M::BarredPutOffered, "barred-put-offered"),
    (M::UnmarkedPickNarrowed, "unmarked-pick-narrowed"),
    (M::CantHaveCountersOffered, "cant-have-counters-offered"),
    (
        M::CountersScanIgnoresOtherUses,
        "counters-scan-ignores-other-uses",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MayHiddenUncastableAsked,
        &["608.2d"],
        &["a-real-hidden-counterspell-is-not-asked-about-with-no-spell-to-counter"],
    ),
    (
        M::StoppedGainOffered,
        &["118.12"],
        &["a-real-may-gain-life-is-no-choice-for-a-player-who-cannot-gain"],
    ),
    (
        M::TurnUpEffectIgnoresCant,
        &["101.2"],
        &["a-granted-turn-up-barred-by-an-effect-exiles-the-card-and-offers-it"],
    ),
    (
        M::BarredTurnUpOffered,
        &["116.2b"],
        &["a-real-aura-keeps-a-manifested-creature-card-from-being-turned-up-for-its-mana-cost"],
    ),
    (
        M::BarredPutOffered,
        &["608.2d", "101.2", "614.17"],
        &[
            "no-question-to-put-a-card-that-cannot-enter",
            "no-question-to-may-put-a-card-that-cannot-enter-goes-to-hand",
            "no-question-to-may-put-a-revealed-library-creature-that-cannot-enter",
            "no-question-to-pick-a-graveyard-card-that-cannot-enter",
            "no-question-to-look-put-a-creature-that-cannot-enter",
            "no-option-to-return-a-card-that-cannot-enter-to-the-battlefield",
            "no-question-to-return-face-down-land-when-permanents-cannot-enter",
            "mandatory-split-pick-keeps-barred-card-out-of-hand",
            "no-question-to-put-a-revealed-card-with-a-counter-that-cannot-enter",
            "no-question-to-put-a-looked-at-card-attacking-that-cannot-enter",
            "no-question-to-return-a-graveyard-creature-attacking-that-cannot-enter",
            "no-question-to-put-an-attached-graveyard-creature-that-cannot-enter",
            "no-question-to-put-a-graveyard-card-with-a-counter-that-cannot-enter",
            "a-graveyard-bird-that-cannot-enter-is-left-out-beside-one-in-hand",
            "a-copy-of-a-reveal-with-counter-spell-offers-no-barred-creature",
        ],
    ),
    (
        M::UnmarkedPickNarrowed,
        &["101.3", "614.17"],
        &[
            "choosing-a-barred-graveyard-card-for-each-player-is-still-legal",
            "choosing-barred-mana-value-graveyard-cards-is-still-legal",
        ],
    ),
    (
        M::CantHaveCountersOffered,
        &["614.17b"],
        &[
            "a-real-upkeep-counters-offer-skips-creature-that-cant-have-counters",
            "a-real-menace-counter-pick-excludes-creature-that-cant-have-counters",
            "a-real-blight-pick-excludes-creature-that-cant-have-counters",
            "a-counter-pick-followed-by-a-reused-set-register-still-prunes",
        ],
    ),
    (
        M::CountersScanIgnoresOtherUses,
        &["614.17b"],
        &[
            "a-counter-pick-with-a-second-effect-still-offers-barred-creatures",
            "a-real-counter-and-effect-pick-still-offers-creature-when-counters-forbidden",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MayHiddenUncastableAsked, "gx-core::exec::choice"),
    (M::StoppedGainOffered, "gx-core::exec::choice"),
    (M::BarredTurnUpOffered, "gx-core::control::special"),
    (M::BarredPutOffered, "gx-core::exec::library"),
    (M::UnmarkedPickNarrowed, "gx-core::exec::choice"),
    (M::CantHaveCountersOffered, "gx-core::control::choose"),
    (M::CountersScanIgnoresOtherUses, "gx-core::exec::choice"),
];
