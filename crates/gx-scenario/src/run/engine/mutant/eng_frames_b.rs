//! `gx-scenario::run::engine::mutant::eng_frames_b`: engine points for the Class
//! level designation and the Case solved designation (CR 717.2c, 717.3, 720.3,
//! 720.3a, 720.3b, 720.3c). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngFramesB;
    /// A resolving Class level bar raises no level, so "becomes level N" never
    /// happens (CR 717.2c).
    ClassBarGainsNoLevel,
    /// A Class's abilities under no level bar stop working once it is above
    /// level 1 (CR 717.3).
    ClassUnbarredLapses,
    /// A resolving "to solve" trigger solves nothing (CR 720.3a).
    CaseSolveSkipped,
    /// A "to solve" trigger whose condition is false as it resolves solves the
    /// Case anyway (CR 603.4, 720.3a).
    CaseSolveIgnoresIf,
    /// The solve event is emitted but the Case keeps no solved designation
    /// (CR 720.3b).
    SolvedDesignationDropped,
    /// A "Solved" trigger works whether or not its Case is solved (CR 720.3c).
    SolvedGateIgnoresDesignation,
    /// A seat's player rules are read before layer 6, so a permanent that lost
    /// all abilities still gives them (wrong, CR 613.10).
    PlayerRuleIgnoresLayerSix,
    /// A rule about the player works whatever the level of its Class, and whether or not its Case
    /// is solved (wrong, CR 717.2a, 720.3c).
    PlayerRuleIgnoresItsGate,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ClassBarGainsNoLevel, "class-bar-gains-no-level"),
    (M::ClassUnbarredLapses, "class-unbarred-lapses"),
    (M::CaseSolveSkipped, "case-solve-skipped"),
    (M::CaseSolveIgnoresIf, "case-solve-ignores-if"),
    (M::SolvedDesignationDropped, "solved-designation-dropped"),
    (
        M::SolvedGateIgnoresDesignation,
        "solved-gate-ignores-designation",
    ),
    (M::PlayerRuleIgnoresLayerSix, "player-rule-ignores-layer-six"),
    (M::PlayerRuleIgnoresItsGate, "player-rule-ignores-its-gate"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const CLASS: &str = "an-unbarred-ability-works-after-the-class-gains-a-level";
const SOLVES: &str = "a-case-with-an-empty-hand-solves-at-the-end-step-and-its-solved-ability-works";
const UNSOLVED: &str = "an-unsolved-case-does-not-use-its-solved-ability";
const FAILS: &str = "a-case-is-not-solved-when-its-condition-fails-on-resolution";
const STAYS: &str = "a-solved-case-stays-solved-when-its-condition-no-longer-holds";

const EXTRA_LAND: &str = "a-real-class-lets-another-land-be-played-from-level-two-on";
const TOP_AT_THREE: &str = "a-real-class-lets-creatures-be-cast-from-the-top-at-level-three-only";
const TOP_SOLVED: &str = "a-real-case-lets-cards-be-played-from-the-top-only-once-solved";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ClassBarGainsNoLevel, &["717.2c"], &[CLASS]),
    (M::ClassUnbarredLapses, &["717.3"], &[CLASS]),
    (M::CaseSolveSkipped, &["720.3", "720.3a"], &[SOLVES]),
    (M::CaseSolveIgnoresIf, &["720.3a"], &[FAILS]),
    (M::SolvedDesignationDropped, &["720.3b"], &[SOLVES, STAYS]),
    (M::SolvedGateIgnoresDesignation, &["720.3c"], &[UNSOLVED]),
    (M::PlayerRuleIgnoresLayerSix, &["613.10"], &["a-player-rule-reads-what-the-layers-made"]),
    (M::PlayerRuleIgnoresItsGate, &["720.3c", "305.2", "611.3a"], &[EXTRA_LAND, TOP_AT_THREE, TOP_SOLVED]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ClassBarGainsNoLevel, "gx-core::control::resolve::levels"),
    (M::ClassUnbarredLapses, "gx-core::control::player_rules"),
    (M::CaseSolveSkipped, "gx-core::control::resolve::levels"),
    (M::CaseSolveIgnoresIf, "gx-core::control::resolve"),
    (M::SolvedDesignationDropped, "gx-state::event::emit::faces"),
    (M::SolvedGateIgnoresDesignation, "gx-view::trig_index::rebuild"),
    (M::PlayerRuleIgnoresLayerSix, "gx-core::control::player_rules"),
    (M::PlayerRuleIgnoresItsGate, "gx-view::chars::level"),
];
