// group: EngManaRoutine + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_mana_routine`: the engine point for
//! carrying a non-stack mana ability's routine id into `Exec` (CR 605.3b,
//! 603.7). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngManaRoutine;
    /// A non-stack mana ability omits its routine id when launching `Exec`,
    /// leaving `Exec::routine_id` returning 0 so `DELAY` and `ADD_EFFECT`
    /// cannot resolve program parts (CR 605.3b, 603.7).
    NonStackManaRoutineOmitted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::NonStackManaRoutineOmitted,
    "nonstack-mana-routine-omitted",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::NonStackManaRoutineOmitted,
    &["605.3b", "603.7b"],
    &["a-real-mana-ability-schedules-a-delayed-upkeep-draw-trigger"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::NonStackManaRoutineOmitted,
    "gx-core::control::activate::stages",
)];
