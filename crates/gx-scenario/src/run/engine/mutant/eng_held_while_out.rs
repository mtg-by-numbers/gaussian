// group: EngHeldWhileOut + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_held_while_out`: the engine points of a borrowing
//! that ends while the permanent is phased out (CR 302.6, 702.26d), each a one-line wrong
//! branch in `gx-core::control::follow::while_out` behind `gx_state::mutant::on`
//! (docs/hld/16-scenarios.md, "Engine points").

group! {
    EngHeldWhileOut;
    /// A permanent that was back with its owner before their turn began counts as new for
    /// them once it is phased in.
    BackWhileOutIsNew,
    /// What is remembered of one time out is still read after a later borrowing.
    HeldWhileOutStays,
    /// A borrower's turn counts for the player who has the permanent after them.
    HeldWhileOutByAnyone,
    /// An Aura that is phased out with the permanent counts as gone.
    HeldWhileOutUnderAnAura,
    /// Nothing is remembered in a turn whose untap step is skipped.
    HeldWhileOutNeedsAnUntapStep,
    /// An untap step added to a turn counts as the beginning of it.
    HeldWhileOutInAnAddedUntap,
}

/// The name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BackWhileOutIsNew, "back-while-out-is-new"),
    (M::HeldWhileOutStays, "held-while-out-stays"),
    (M::HeldWhileOutByAnyone, "held-while-out-by-anyone"),
    (M::HeldWhileOutUnderAnAura, "held-while-out-under-an-aura"),
    (M::HeldWhileOutNeedsAnUntapStep, "held-while-out-needs-an-untap-step"),
    (M::HeldWhileOutInAnAddedUntap, "held-while-out-in-an-added-untap"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BackWhileOutIsNew,
        &["302.6", "702.26"],
        &[
            "a-creature-back-from-a-borrower-while-phased-out-can-tap",
            "a-creature-back-from-a-borrower-while-phased-out-can-attack",
        ],
    ),
    (M::HeldWhileOutStays, &["302.6"], &["a-creature-back-while-phased-out-is-new-after-a-later-borrowing"]),
    (M::HeldWhileOutByAnyone, &["302.6"], &["a-creature-back-from-two-borrowers-while-phased-out-is-new"]),
    (
        M::HeldWhileOutUnderAnAura,
        &["302.6"],
        &["a-phased-out-creature-whose-control-ends-in-its-owners-turn-is-new"],
    ),
    (
        M::HeldWhileOutNeedsAnUntapStep,
        &["302.6"],
        &["a-creature-back-while-phased-out-can-tap-after-a-skipped-untap-step"],
    ),
    (
        M::HeldWhileOutInAnAddedUntap,
        &["302.6"],
        &["a-creature-back-during-the-turn-is-new-after-an-added-untap-step"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BackWhileOutIsNew, "gx-core::control::follow"),
    (M::HeldWhileOutStays, "gx-core::control::follow"),
    (M::HeldWhileOutByAnyone, "gx-core::control::follow"),
    (M::HeldWhileOutUnderAnAura, "gx-core::control::follow"),
    (M::HeldWhileOutNeedsAnUntapStep, "gx-core::control::follow"),
    (M::HeldWhileOutInAnAddedUntap, "gx-core::control::follow"),
];
