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
    /// A card in exile that may be cast without paying its mana cost is offered as its printed face
    /// alone: no half of a split card, no Adventure, no back face (CR 601.3e, 118.9). The same module.
    FreePermitListsThePrintedFace,
    /// The same of a permission to spend mana of any type or colour, or to pay {2} instead (CR
    /// 601.3e, 609.4b, 701.65a). The same module.
    PricedPermitListsThePrintedFace,
    /// A half or an Adventure cast with mana of any type, or for {2}, is priced as its own cost once
    /// its cast begins (CR 609.4b, 701.65a). Engine point in `gx-core::control::cast::price`.
    CastPriceForgotten,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::PermitsListPlainCardsOnly,
        "permits-list-plain-cards-only",
    ),
    (M::PermitOffersFused, "permit-offers-fused"),
    (M::FreePermitListsThePrintedFace, "free-permit-lists-the-printed-face"),
    (M::PricedPermitListsThePrintedFace, "priced-permit-lists-the-printed-face"),
    (M::CastPriceForgotten, "cast-price-forgotten"),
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
    (
        M::FreePermitListsThePrintedFace,
        &["601.3e", "702.127a", "702.170d"],
        &[
            "a-real-attack-lets-a-half-and-an-adventure-be-cast-for-nothing",
            "a-real-aftermath-card-is-cast-from-exile-for-nothing-as-its-first-half",
            "a-real-plotted-adventurer-card-is-cast-as-its-adventure",
            "a-real-prototype-card-cast-for-nothing-may-be-prototyped",
        ],
    ),
    (
        M::PricedPermitListsThePrintedFace,
        &["601.3e", "609.4b", "701.65a"],
        &[
            "a-real-adventure-is-cast-from-exile-with-mana-of-any-type",
            "a-real-airbent-card-is-cast-as-its-other-face-for-two",
            "a-real-back-face-is-cast-from-exile-with-mana-of-any-type",
            "a-real-half-is-cast-from-exile-with-mana-of-any-colour",
            "a-real-half-is-cast-from-exile-with-mana-of-any-type",
            "a-real-prototype-card-is-cast-prototyped-with-mana-of-any-type",
        ],
    ),
    (
        M::CastPriceForgotten,
        &["601.3e", "609.4b", "701.65a", "702.162a"],
        &[
            "a-real-adventure-is-cast-from-exile-with-mana-of-any-type",
            "a-real-airbent-card-is-cast-as-its-other-face-for-two",
            "a-real-half-is-cast-from-exile-with-mana-of-any-colour",
            "a-real-converted-spell-from-exile-spends-mana-of-any-type",
            "a-real-half-is-cast-from-exile-with-mana-of-any-type",
            "a-real-prototype-card-is-cast-prototyped-with-mana-of-any-type",
        ],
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
    (
        M::FreePermitListsThePrintedFace,
        "gx-core::control::cast::origin::faced",
    ),
    (
        M::PricedPermitListsThePrintedFace,
        "gx-core::control::cast::origin::faced",
    ),
    (
        M::CastPriceForgotten,
        "gx-core::control::cast::price",
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
