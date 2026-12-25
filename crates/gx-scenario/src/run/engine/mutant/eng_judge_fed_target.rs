// group: EngJudgeFedTarget + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_judge_fed_target`: the engine points for a target that costs
//! more than can be paid, beside a mana ability whose source can be given up for the mana it costs, or
//! that needs a total of power (CR 113.7a, 601.2f, 602.5b, 605.3a). Compiled in a debug build only.

group! {
    EngJudgeFedTarget;
    /// Beside a mana ability whose source can be given up for the mana it costs, nothing is told of
    /// what cannot be paid, so a target that costs too much is offered (wrong, CR 601.2f, 601.2h).
    TargetTaxFedSourceInDoubt,
    /// A mana ability that needs a total of power could come on with any tap, so nothing is told of
    /// what cannot be paid beside it, and a target that costs too much is offered (wrong, CR 601.2f,
    /// 601.2h).
    JudgePowerTotalInDoubt,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] =
    &[(M::TargetTaxFedSourceInDoubt, "target-tax-fed-source-in-doubt"), (M::JudgePowerTotalInDoubt, "judge-power-total-in-doubt")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::TargetTaxFedSourceInDoubt,
    &["601.2f", "601.2h"],
    &["a-taxed-target-is-not-offered-beside-a-source-that-can-be-given-up-while-its-ability-is-paid-for"],
), (
    M::JudgePowerTotalInDoubt,
    &["601.2f", "601.2h"],
    &["a-taxed-target-is-not-offered-beside-a-source-that-needs-more-power-than-there-is"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::TargetTaxFedSourceInDoubt, "gx-core::control::question"), (M::JudgePowerTotalInDoubt, "gx-core::control::question::steady")];
