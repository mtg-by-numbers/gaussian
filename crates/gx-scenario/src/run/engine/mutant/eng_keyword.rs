//! `gx-scenario::run::engine::mutant::eng_keyword`: engine points for keyword
//! rules whose behaviour sits in `gx-core` (CR 702.33g, 701.19c, 702.100a). A variant is
//! a one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only. To add one: a variant, a
//! `POINTS` row, a `SCOPED` row, a `HOMES` row and the `on(..)` call site.

group! {
    EngKeyword;
    /// A spell that was not kicked still announces its kicked-only target
    /// (CR 702.33g, 601.2c).
    UnkickedAnnouncesKickedTarget,
    /// A kick whose kicked-only target has no legal candidate is still offered
    /// (CR 702.33g, 601.2c).
    KickDeadEndUnchecked,
    /// A regeneration shield replaces a destruction that can't be regenerated
    /// (CR 701.19c).
    NoRegenShieldApplies,
    /// A reselected attacker may be pointed at its own controller (CR 508.7c).
    ReselectOffersAttackingSeat,
    /// A trigger's subject test reads no characteristic of its source, so
    /// "greater than this creature's power" compares with 0 (CR 702.100a,
    /// 603.2).
    TriggerOperandUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::UnkickedAnnouncesKickedTarget, "unkicked-announces-kicked-target"),
    (M::KickDeadEndUnchecked, "kick-dead-end-unchecked"),
    (M::NoRegenShieldApplies, "no-regen-shield-applies"),
    (M::ReselectOffersAttackingSeat, "reselect-offers-attacking-seat"),
    (M::TriggerOperandUnread, "trigger-operand-unread"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UnkickedAnnouncesKickedTarget,
        &["702.33g", "601.4"],
        &["an-unkicked-spell-announces-no-kicked-only-target"],
    ),
    (
        M::KickDeadEndUnchecked,
        &["702.33", "702.33g"],
        &["a-kick-with-no-legal-kicked-only-target-is-not-offered"],
    ),
    (
        M::NoRegenShieldApplies,
        &["701.19c"],
        &[
            "a-destroy-that-cant-be-regenerated-ignores-the-shield",
            "cant-be-regenerated-does-not-stop-the-regenerate-ability",
        ],
    ),
    (
        M::ReselectOffersAttackingSeat,
        &["508.7c"],
        &["a-reselect-cannot-name-the-controller-or-a-defender-out-of-range", "a-reselected-attacker-attacks-the-new-defender-but-did-not-attack-again"],
    ),
    (
        M::TriggerOperandUnread,
        &["702.100a"],
        &["a-real-evolve-creature-grows-on-greater-power-or-toughness"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UnkickedAnnouncesKickedTarget, "gx-core::control::cast::announce"),
    (M::KickDeadEndUnchecked, "gx-core::control::cast::announce"),
    (M::NoRegenShieldApplies, "gx-core::replace::regen"),
    (M::ReselectOffersAttackingSeat, "gx-core::control::combat::reselect"),
    (M::TriggerOperandUnread, "gx-core::trigger::operand"),
];
