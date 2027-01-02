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
    /// A trigger knows nothing of a permanent it is about that phased out before it resolved
    /// (wrong, CR 702.26b, 608.2h: it takes how it last was).
    PhasedOutMemberUnknown,
    /// A trigger reads a permanent that has phased in again as it was when it phased out (wrong, CR 608.2h,
    /// 702.26d).
    PhasedInMemberIsTheOldOne,
    /// A trigger reads a permanent that phased out twice, or phased in and then left, as it was the first time
    /// (wrong, CR 608.2h: what is last known).
    PhasedMemberKeepsItsFirstImage,
    /// A trigger reads a permanent that left the game with its owner while it was phased out as it was out there
    /// (wrong, CR 702.26b).
    PhasedOutMemberSeenAsItLeaves,
    /// An effect on all that a trigger is about reaches a permanent of them that is phased out (wrong, CR 702.26e).
    SetTakesAPhasedOutMember,
}

/// The name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PhasedOutControlReverts, "phased-out-control-reverts"),
    (M::LeaverPhasedOutWaits, "leaver-phased-out-waits"),
    (M::LeaverWaitNeverEnds, "leaver-wait-never-ends"),
    (M::LeaverControlReturnsAtPhaseIn, "leaver-control-returns-at-phase-in"),
    (M::PhasedOutExileWaits, "phased-out-exile-waits"),
    (M::ReturnedControlIsNeverNew, "returned-control-is-never-new"),
    (M::PhasedOutMemberUnknown, "phased-out-member-unknown"),
    (M::PhasedInMemberIsTheOldOne, "phased-in-member-is-the-old-one"),
    (M::PhasedMemberKeepsItsFirstImage, "phased-member-keeps-its-first-image"),
    (M::PhasedOutMemberSeenAsItLeaves, "phased-out-member-seen-as-it-leaves"),
    (M::SetTakesAPhasedOutMember, "set-takes-a-phased-out-member"),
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
    (
        M::PhasedOutMemberUnknown,
        &["608.2h"],
        &[
            "life-equal-to-the-toughness-of-a-creature-that-phased-out-is-gained",
            "the-controller-of-an-attacker-that-phased-out-loses-the-life-all-the-same",
            "the-player-that-an-attacker-attacked-is-the-defending-player-after-it-phased-out",
            "a-creature-that-phased-out-deals-damage-equal-to-the-power-it-had",
            "an-attacker-that-phased-out-attacked-you-all-the-same",
            "an-ability-reads-its-source-that-phased-out-with-the-anthem-it-had",
            "an-ability-reads-its-source-that-phased-out-with-the-equipment-it-had",
            "an-ability-reads-its-source-that-phased-out-as-it-was-then-when-its-owner-leaves",
            "an-ability-gains-life-by-the-lifelink-its-source-that-phased-out-had",
            "an-attack-trigger-reads-its-source-that-phased-out-with-the-anthem-it-had",
            "an-aura-that-phased-out-deals-its-damage-by-the-power-its-host-last-had",
            "a-station-ability-counts-the-power-of-a-tapped-creature-that-phased-out",
            "a-real-countered-ability-is-copied-with-its-source-as-it-phased-out",
            "a-token-copies-a-creature-that-phased-out",
        ],
    ),
    (
        M::PhasedInMemberIsTheOldOne,
        &["608.2h", "702.26d"],
        &[
            "a-creature-that-phased-in-again-is-read-as-it-is-now-by-a-trigger-that-waits",
            "an-ability-reads-its-source-that-phased-in-again-as-it-is-now",
        ],
    ),
    (
        M::PhasedMemberKeepsItsFirstImage,
        &["608.2h"],
        &[
            "a-creature-that-phased-out-twice-is-read-as-it-was-the-second-time",
            "a-creature-that-phased-out-and-in-and-then-died-is-read-as-it-died",
            "two-triggers-each-read-a-creature-as-it-phased-out-the-second-time",
            "an-ability-reads-its-source-that-phased-out-and-in-and-then-died-as-it-died",
            "an-ability-reads-its-source-that-phased-out-twice-as-it-was-the-second-time",
            "a-real-countered-ability-is-copied-with-its-source-as-it-died-after-it-phased-in",
        ],
    ),
    (
        M::PhasedOutMemberSeenAsItLeaves,
        &["702.26b"],
        &[
            "a-creature-that-phased-out-is-read-as-it-was-then-when-its-owner-leaves",
            "an-ability-reads-its-source-that-phased-out-as-it-was-then-when-its-owner-leaves",
        ],
    ),
    (
        M::SetTakesAPhasedOutMember,
        &["702.26e"],
        &[
            "a-creature-that-phased-out-is-not-taken-by-a-trigger-that-knows-it",
            "a-creature-that-phased-out-keeps-its-colour-though-a-trigger-knows-it",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PhasedOutControlReverts, "gx-core::control::follow"),
    (M::LeaverPhasedOutWaits, "gx-core::control::phasing"),
    (M::LeaverWaitNeverEnds, "gx-core::exec::status"),
    (M::LeaverControlReturnsAtPhaseIn, "gx-core::control::follow"),
    (M::PhasedOutExileWaits, "gx-core::control::follow"),
    (M::ReturnedControlIsNeverNew, "gx-core::control::follow"),
    (M::PhasedOutMemberUnknown, "gx-core::act::lki"),
    (M::PhasedInMemberIsTheOldOne, "gx-core::act::lki::read"),
    (M::PhasedMemberKeepsItsFirstImage, "gx-state::event::emit::triggers::lki"),
    (M::PhasedOutMemberSeenAsItLeaves, "gx-state::event::emit::triggers::lki"),
    (M::SetTakesAPhasedOutMember, "gx-core::exec::sets"),
];
