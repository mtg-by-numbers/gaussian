//! `gx-scenario::run::engine::mutant::m1p_impulse`: the wrong engines of the
//! M1P-1 lane (impulse draw). An engine point is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

use super::hooks::Hooks;

group! {
    M1pImpulse;
    /// A permission to cast a card from another zone lists a card with one face
    /// and the plain layout only: none with bestow, no prototype, split,
    /// Adventurer or double-faced one (CR 702.103a, 702.160a, 709.3, 712.8,
    /// 716.3). Engine point in `gx-core::control::cast::origin::faced`.
    PermitsListPlainCardsOnly,
    /// A split card with fuse is offered fused from exile under a permission to
    /// play it, which only a hand allows (CR 702.102a). The same module.
    PermitOffersFused,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::PermitsListPlainCardsOnly,
        "permits-list-plain-cards-only",
    ),
    (M::PermitOffersFused, "permit-offers-fused"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PermitsListPlainCardsOnly,
        &["601.3e", "702.103a"],
        &[
            "a-real-bestow-card-is-cast-bestowed-from-exile-by-a-may-play",
            "a-real-prototype-card-is-cast-prototyped-from-a-graveyard-by-a-may-play",
            "a-real-split-card-is-cast-as-either-half-from-exile-by-a-may-play",
            "a-real-double-faced-card-is-cast-by-its-castable-faces-under-a-may-play",
            "a-real-adventurer-card-is-cast-as-its-adventure-from-exile-by-a-may-play",
            "a-real-adventurer-card-on-top-of-the-library-is-cast-as-its-creature",
        ],
    ),
    (
        M::PermitOffersFused,
        &["702.102a"],
        &["a-real-split-card-is-cast-as-either-half-from-exile-by-a-may-play"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::PermitsListPlainCardsOnly,
        "gx-core::control::cast::origin::faced",
    ),
    (
        M::PermitOffersFused,
        "gx-core::control::cast::origin::faced",
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
