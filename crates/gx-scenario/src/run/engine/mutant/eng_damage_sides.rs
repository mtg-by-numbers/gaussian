// group: EngDamageSides + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_damage_sides`: engine points for a
//! damage trigger that tests both the source and the damaged object (CR 603.2,
//! 120.3). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`, compiled in a debug build only.

group! {
    EngDamageSides;
    /// The source of the damage is not tested, so any object's damage to a
    /// creature triggers (wrong, CR 603.2).
    DamagePairSourceIgnored,
    /// The source's test reads the damaged object (wrong, CR 603.2, 120.3).
    DamagePairReadsRecipient,
    /// A row about the source does not test the damaged object, so damage to anything triggers
    /// (wrong, CR 603.2).
    PairedRecipientIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DamagePairSourceIgnored, "damage-pair-source-ignored"),
    (M::DamagePairReadsRecipient, "damage-pair-reads-recipient"),
    (M::PairedRecipientIgnored, "damage-pair-recipient-ignored"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DamagePairSourceIgnored,
        &["603.7c"],
        &["a-real-damage-trigger-tests-its-source-and-the-creature-it-hit"],
    ),
    (
        M::DamagePairReadsRecipient,
        &["603.7c"],
        &["a-real-damage-trigger-tests-its-source-and-the-creature-it-hit"],
    ),
    (
        M::PairedRecipientIgnored,
        &["603.1"],
        &["a-real-damage-trigger-on-a-planeswalker-tests-its-source-and-what-it-hit"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DamagePairSourceIgnored, "gx-core::trigger::dmgtrig"),
    (M::DamagePairReadsRecipient, "gx-core::trigger::dmgtrig"),
    (M::PairedRecipientIgnored, "gx-core::trigger::dmgtrig"),
];
