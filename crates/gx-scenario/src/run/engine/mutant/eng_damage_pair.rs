// group: EngDamagePair + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_damage_pair`: engine points for
//! per-turn (source, recipient) damage-pair tracking (`marks::link::DAMAGE_PAIR`;
//! CR 120.3, 400.7, 603.10a). Each variant turns on a `gx_state::mutant::on`
//! branch in `gx-core` in debug builds only.

group! {
    EngDamagePair;
    /// `damage_results` never stages a `DAMAGE_PAIR` row (wrong, CR 120.3, 603.10a).
    DamagePairNeverWritten,
    /// Damage-pair reader ignores the source owner and matches any damage pair
    /// for the recipient (wrong, CR 120.3).
    DamagePairIgnoresSource,
    /// Turn sweep skips `DAMAGE_PAIR` rows at `TurnBegin` (wrong, CR 120.3).
    PairSurvivesTurn,
    /// Damage-pair reader matches the slot alone and ignores incarnation bits
    /// after a zone change (wrong, CR 400.7, 120.3).
    PairIgnoresIncarnation,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DamagePairNeverWritten, "damage-pair-never-written"),
    (M::DamagePairIgnoresSource, "damage-pair-ignores-source"),
    (M::PairSurvivesTurn, "damage-pair-survives-turn"),
    (M::PairIgnoresIncarnation, "damage-pair-ignores-incarnation"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const DIES: &str = "creature-dealt-damage-by-source-this-turn-dies-triggers";
const BLINK: &str = "creature-returned-after-damage-by-source-does-not-trigger";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::DamagePairNeverWritten, &["120.3", "603.10a"], &[DIES]),
    (M::DamagePairIgnoresSource, &["120.3"], &[DIES]),
    (M::PairSurvivesTurn, &["120.3"], &[DIES]),
    (M::PairIgnoresIncarnation, &["400.7", "120.3"], &[BLINK]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DamagePairNeverWritten, "gx-core::act"),
    (M::DamagePairIgnoresSource, "gx-core::facts"),
    (M::PairSurvivesTurn, "gx-core::control::activate::costs"),
    (M::PairIgnoresIncarnation, "gx-core::facts"),
];
