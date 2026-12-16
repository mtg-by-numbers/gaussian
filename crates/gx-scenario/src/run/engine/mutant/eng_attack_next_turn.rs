// group: EngAttackNextTurn + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_attack_next_turn`: engine points for
//! "during a player's next turn, that player's creatures attack an object if able"
//! (CR 508.1d, 508.1c, 611.2a, 500.1). Each is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on
//! for each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngAttackNextTurn;
    /// The requirement binds the controller of the ability, not the player it
    /// named (wrong, CR 508.1d).
    WalkerRequirementBindsController,
    /// The requirement outlives the turn it applied to (wrong, CR 611.2a, 500.1).
    WalkerRequirementNeverEnds,
    /// The creature must attack, but may attack anything (wrong, CR 508.1d).
    AttackerMayAttackAnybody,
    /// A creature that cannot attack is required to (wrong, CR 508.1c, 508.1d).
    UnableAttackerIsForced,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::WalkerRequirementBindsController, "attack-next-turn-binds-controller"),
    (M::WalkerRequirementNeverEnds, "attack-next-turn-never-ends"),
    (M::AttackerMayAttackAnybody, "attack-next-turn-attacks-anybody"),
    (M::UnableAttackerIsForced, "attack-next-turn-forces-the-unable"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const FORCED: &str = "a-real-planeswalker-makes-the-targets-creatures-attack-it-next-turn";
const ONLY: &str = "a-real-planeswalkers-requirement-holds-only-in-the-targets-next-turn";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::WalkerRequirementBindsController, &["508.1d"], &[FORCED, ONLY]),
    (M::WalkerRequirementNeverEnds, &["508.1d"], &[ONLY]),
    (M::AttackerMayAttackAnybody, &["508.1d"], &[FORCED]),
    (M::UnableAttackerIsForced, &["508.1d"], &[FORCED]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::WalkerRequirementBindsController, "gx-core::exec"),
    (M::WalkerRequirementNeverEnds, "gx-core::control::step"),
    (M::AttackerMayAttackAnybody, "gx-core::control::combat::require"),
    (M::UnableAttackerIsForced, "gx-core::control::combat::attack"),
];
