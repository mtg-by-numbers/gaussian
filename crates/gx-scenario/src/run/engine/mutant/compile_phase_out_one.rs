// group: CompilePhaseOutOne + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::compile_phase_out_one`: the wrong compiles and the
//! engine point of one object that phases out (CR 702.26a, 702.26d), each a
//! `toggle::on("name")` branch in `gx-compile` ([`toggle`]) or an engine point in `gx-core`
//! ([`POINTS`]).

group! {
    CompilePhaseOutOne;
    /// A permanent told to phase out leaves the battlefield: abilities see it go and a
    /// token ceases to exist (wrong, CR 702.26d).
    PhaseOutLeavesTheBattlefield,
    /// Whatever object the text names, the ability's own source phases out (wrong,
    /// CR 702.26b).
    PhaseOutTakesTheSource,
    /// A phased-out permanent phases in at the next untap step of any player (wrong,
    /// CR 702.26a).
    PhasesInAtAnyUntapStep,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PhaseOutLeavesTheBattlefield,
        &["702.26d"],
        &[
            "a-real-creature-phases-itself-out-under-a-destroy-spell-and-returns-at-its-untap-step",
            "a-real-spell-phases-out-a-token-which-still-exists-as-it-returns",
        ],
    ),
    (
        M::PhaseOutTakesTheSource,
        &["702.26a"],
        &[
            "a-real-aura-phases-out-its-host-and-returns-with-it",
            "a-real-equipment-phases-out-its-host-and-returns-with-it",
            "real-abilities-that-phase-out-a-target-obey-whose-creature-it-is",
        ],
    ),
    (
        M::PhasesInAtAnyUntapStep,
        &["702.26a"],
        &[
            "a-real-spells-target-phases-in-at-its-own-controllers-untap-step-not-the-casters",
            "real-creatures-that-phase-themselves-out-return-at-their-controllers-untap-step",
        ],
    ),
];

/// The module each wrong compile or engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::PhaseOutLeavesTheBattlefield,
        "gx-compile::routine::keyword_act",
    ),
    (M::PhaseOutTakesTheSource, "gx-compile::routine::keyword_act"),
    (M::PhasesInAtAnyUntapStep, "gx-core::control::phasing"),
];

/// The `gx_state::mutant::on` names the engine points turn on.
pub const POINTS: &[(M, &str)] = &[(M::PhasesInAtAnyUntapStep, "phases-in-at-any-untap-step")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle` (`None`: point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::PhaseOutLeavesTheBattlefield => Some("phase-out-leaves-the-battlefield"),
        M::PhaseOutTakesTheSource => Some("phase-out-takes-the-source"),
        M::PhasesInAtAnyUntapStep => None,
    }
}
