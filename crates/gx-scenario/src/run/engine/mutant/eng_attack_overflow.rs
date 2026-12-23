// group: EngAttackOverflow + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_attack_overflow`: the engine point of a declaration
//! of attackers with more trigger matches than the in-place list holds (CR 603.2, 508.3b), a
//! one-line wrong branch behind `gx_state::mutant::on` (docs/hld/16-scenarios.md, "Engine points").

group! {
    EngAttackOverflow;
    /// A declaration whose matches outgrow the in-place list triggers nothing.
    AttackOverflowTriggersNothing,
}

/// The name each variant turns on.
pub const POINTS: &[(M, &str)] =
    &[(M::AttackOverflowTriggersNothing, "attack-overflow-triggers-nothing")];

/// No engine point is rule-wide: it is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const TEN: &str = "thirty-four-attackers-heard-by-ten-permanents-all-trigger";

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] =
    &[(M::AttackOverflowTriggersNothing, &["508.3b"], &[TEN])];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] =
    &[(M::AttackOverflowTriggersNothing, "gx-core::trigger::attack")];
