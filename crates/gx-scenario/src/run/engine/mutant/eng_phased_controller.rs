// group: EngPhasedController + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_phased_controller`: the engine points of whose
//! untap step a permanent phases in at when another player controlled it (CR 702.26a,
//! 702.26n), each a one-line wrong branch in `gx-core` behind `gx_state::mutant::on`
//! (docs/hld/16-scenarios.md, "Engine points").

group! {
    EngPhasedController;
    /// A phased-out permanent goes back to the controller it has with no effect, so it
    /// phases in at that player's untap step (CR 702.26a).
    PhasedOutControlReverts,
    /// What phased out under a player who has left does not phase in at the untap step
    /// after that player's next turn would have begun (CR 702.26n).
    LeaverPhasedOutWaits,
    /// An effect phases it in first, and the mark stays: when it phases out again, it
    /// phases in at the next player's untap step (CR 702.26n).
    LeaverWaitNeverEnds,
    /// Control of what a leaver had taken goes back only as it phases in, so it is new in
    /// the turn that has begun (CR 302.6, 702.26n).
    LeaverControlReturnsAtPhaseIn,
    /// A phased-out permanent that no player in the game controls is not exiled (CR 800.4c).
    PhasedOutExileWaits,
    /// A control that ends during a turn returns the permanent as if since the turn began
    /// (CR 302.6).
    ReturnedControlIsNeverNew,
}

/// The name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PhasedOutControlReverts, "phased-out-control-reverts"),
    (M::LeaverPhasedOutWaits, "leaver-phased-out-waits"),
    (M::LeaverWaitNeverEnds, "leaver-wait-never-ends"),
    (M::LeaverControlReturnsAtPhaseIn, "leaver-control-returns-at-phase-in"),
    (M::PhasedOutExileWaits, "phased-out-exile-waits"),
    (M::ReturnedControlIsNeverNew, "returned-control-is-never-new"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PhasedOutControlReverts,
        &["702.26", "702.26a"],
        &[
            "a-creature-borrowed-until-end-of-turn-phases-in-for-the-borrower",
            "a-creature-taken-by-an-aura-phases-in-at-the-takers-untap-step",
        ],
    ),
    (
        M::LeaverPhasedOutWaits,
        &["702.26n"],
        &["a-phased-out-permanent-returns-after-its-controller-leaves"],
    ),
    (
        M::LeaverWaitNeverEnds,
        &["702.26n"],
        &["a-permanent-phased-in-early-after-its-controller-left-waits-for-its-owner"],
    ),
    (M::LeaverControlReturnsAtPhaseIn, &["702.26n"], &["a-phased-out-creature-a-leaver-had-taken-can-attack-in-its-owners-turn"]),
    (M::PhasedOutExileWaits, &["800.4c"], &["a-phased-out-permanent-with-no-controller-left-is-exiled"]),
    (M::ReturnedControlIsNeverNew, &["302.6"], &["a-phased-out-creature-whose-control-ends-in-its-owners-turn-is-new"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PhasedOutControlReverts, "gx-core::control::follow"),
    (M::LeaverPhasedOutWaits, "gx-core::control::phasing"),
    (M::LeaverWaitNeverEnds, "gx-core::exec::status"),
    (M::LeaverControlReturnsAtPhaseIn, "gx-core::control::follow"),
    (M::PhasedOutExileWaits, "gx-core::control::follow"),
    (M::ReturnedControlIsNeverNew, "gx-core::control::follow"),
];
