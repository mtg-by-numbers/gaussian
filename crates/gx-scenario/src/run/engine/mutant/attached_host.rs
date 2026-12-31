// group: AttachedHost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::attached_host`: wrong engines of "attached
//! to a creature you control" (CR 301.5, 303.4, 613): two compile branches in
//! `gx-compile::filter::host` behind `toggle::on` ([`toggle`]), and two engine
//! points in `gx-view::chars::worn`.

group! {
    AttachedHost;
    /// The host's filter is never tested: any attachment matches (wrong, CR 301.5, 303.4).
    HostTestDropped,
    /// "Attacking" of the host is never tested (wrong, CR 508.1, 506.4).
    AttackBitDroppedOnHost,
    /// The host's types are the printed ones, not as layer 4 leaves them
    /// (wrong, CR 613.1d).
    PrintedTypesForHost,
    /// "You" and "an opponent" swap for the host's controller (wrong, CR 109.5, 613.1b).
    HostControllerSwapped,
    /// "Attached to the other creature of the block" matches any attached permanent
    /// (wrong, CR 303.4, 509.3a).
    AttachedToEventObjectAny,
    /// "Attached to the host" matches any attached permanent (wrong, CR 303.4, 608.2h).
    AttachedToHostAny,
    /// "Another creature than the one it is attached to" offers the current host
    /// (wrong, CR 303.4, 115.3).
    HostOfTargetOffered,
    /// "The creature it was attached to" is the target itself (wrong, CR 608.2h, 303.4).
    HostOfTargetIsTarget,
    /// "The creature the enchanted Equipment is attached to" is the Equipment itself
    /// (wrong, CR 303.4, 301.5).
    HostOfHostIsHost,
    /// A trigger's "if enchanted Equipment is attached to a creature" is never tested:
    /// it fires for an Equipment on nothing (wrong, CR 603.4, 303.4).
    HostConditionDropped,
    /// Attached to the event's player matches any attached permanent (wrong, CR 303.4, 603.2).
    AttachedToPlayerIsAny,
    /// A filter on the attached permanent is never tested: any attachment matches (wrong, CR 301.5, 303.4).
    HasAttachedAny,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PrintedTypesForHost, "host-reads-printed-types"),
    (M::HostControllerSwapped, "host-controller-inverted"),
    (M::HasAttachedAny, "has-attached-any"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HasAttachedAny,
        &["109.3"],
        &["a-real-equipment-grants-an-attack-gate-while-another-attached-matches"],
    ),
    (
        M::HostTestDropped,
        &["301.5a", "303.4b"],
        &[
            "a-real-aura-removal-targets-only-an-aura-on-a-creature",
            "a-real-mass-destroy-takes-equipment-on-creatures-and-spares-an-aura-on-a-land",
        ],
    ),
    (
        M::AttackBitDroppedOnHost,
        &["303.4b"],
        &["a-real-mass-return-takes-auras-on-attacking-opponent-creatures"],
    ),
    (
        M::PrintedTypesForHost,
        &["303.4b"],
        &["a-real-aura-removal-counts-a-land-made-a-creature-as-a-creature-host"],
    ),
    (
        M::HostControllerSwapped,
        &["303.4b"],
        &["a-real-aura-removal-skips-an-aura-on-another-seats-creature"],
    ),
    (
        M::AttachedToEventObjectAny,
        &["303.4b"],
        &["a-real-block-destroys-only-the-auras-on-the-blocked-creature"],
    ),
    (
        M::AttachedToHostAny,
        &["303.4b"],
        &["a-real-upkeep-returns-the-host-and-only-its-auras"],
    ),
    (
        M::HostOfTargetOffered,
        &["303.4b"],
        &[
            "an-aura-moves-to-a-creature-other-than-the-one-it-was-on",
            "an-aura-is-gained-and-moved-off-its-host",
        ],
    ),
    (
        M::HostOfTargetIsTarget,
        &["303.4b"],
        &["a-real-destroyed-equipment-damages-the-creature-it-was-attached-to"],
    ),
    (
        M::HostOfHostIsHost,
        &["303.4b"],
        &["an-aura-with-an-equipment-host-destroys-the-creature-the-equipment-is-on"],
    ),
    (
        M::HostConditionDropped,
        &["603.4"],
        &["an-aura-on-an-unattached-equipment-does-not-trigger"],
    ),
    (
        M::AttachedToPlayerIsAny,
        &["608.2h"],
        &[
            "a-real-curse-upkeep-draws-for-each-curse-on-enchanted-player",
            "a-real-aura-counts-only-the-curses-on-the-player-it-enchants",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::HostTestDropped, "gx-compile::filter"),
    (M::AttackBitDroppedOnHost, "gx-compile::filter"),
    // The host byte the filter's `HOST` atom reads is filled in `gx-view`.
    (M::PrintedTypesForHost, "gx-view::chars"),
    (M::PrintedTypesForHost, "gx-compile::filter"),
    (M::HostControllerSwapped, "gx-view::chars"),
    (M::HostControllerSwapped, "gx-compile::filter"),
    (M::AttachedToEventObjectAny, "gx-compile::filter"),
    (M::AttachedToHostAny, "gx-compile::filter"),
    (M::HostOfTargetOffered, "gx-compile::filter"),
    (M::HostOfTargetIsTarget, "gx-compile::filter"),
    (M::HostOfHostIsHost, "gx-compile::filter"),
    (M::HostConditionDropped, "gx-compile::routine::flow"),
    (M::AttachedToPlayerIsAny, "gx-compile::filter"),
    (M::HasAttachedAny, "gx-view::chars"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`; an
/// engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::HostTestDropped => Some("host-filter-ignored"),
        M::AttackBitDroppedOnHost => Some("host-attacking-ignored"),
        M::AttachedToEventObjectAny => Some("attached-to-event-object-any"),
        M::AttachedToHostAny => Some("attached-to-host-any"),
        M::HostOfTargetOffered => Some("host-of-target-offered"),
        M::HostOfTargetIsTarget => Some("host-of-target-is-target"),
        M::HostOfHostIsHost => Some("host-of-host-is-host"),
        M::HostConditionDropped => Some("host-condition-dropped"),
        M::AttachedToPlayerIsAny => Some("attached-to-player-is-any"),
        M::PrintedTypesForHost | M::HostControllerSwapped | M::HasAttachedAny => None,
    }
}
