// group: CrKeywords6 + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_keywords_6`: the wrong lowerings
//! (`gx_front::toggle`) of transmute (CR 702.53a), recover (CR 702.59a) and
//! transfigure (CR 702.71a), forecast (CR 702.57b) and reconfigure (CR 702.151).

group! {
    CrKeywords6;
    /// A card of the same or a lower mana value may be found (wrong, CR
    /// 702.53a).
    TransmuteFindsLowerValues,
    /// The library is not shuffled after the search (wrong, CR 702.53a).
    TransmuteKeepsOrder,
    /// Activation is allowed at any time, not only as a sorcery (wrong, CR
    /// 702.53a).
    TransmuteAnyTime,
    /// A creature of any owner starts the trigger, not only yours (wrong, CR
    /// 702.59a).
    RecoverAnyOwner,
    /// A recover that is not paid leaves the card in the graveyard (wrong, CR
    /// 702.59a).
    RecoverUnpaidStays,
    /// The card returns without any payment asked (wrong, CR 702.59a).
    RecoverNoPayment,
    /// The permanent is not sacrificed as a cost (wrong, CR 702.71a).
    TransfigureKeepsPermanent,
    /// A card of the same or a lower mana value may be found (wrong, CR
    /// 702.71a).
    TransfigureFindsLowerValues,
    /// A card that is not a creature card may be found (wrong, CR 702.71a).
    TransfigureFindsAnyCard,
    /// The library is not shuffled after the search (wrong, CR 702.71a).
    TransfigureKeepsOrder,
    /// Activation is allowed at any time, not only as a sorcery (wrong, CR
    /// 702.71a).
    TransfigureAnyTime,
    /// A forecast ability is activated at any time its owner has priority,
    /// not only in their upkeep (wrong, CR 702.57b).
    ForecastAnyTime,
    /// A forecast ability is activated again the same turn (wrong, CR
    /// 702.57b).
    ForecastEveryTime,
    /// A reconfigure Equipment may attach to itself (wrong, CR 702.151a).
    ReconfigureAttachesItself,
    /// Reconfigure is activated at any time its controller has priority (wrong,
    /// CR 702.151a).
    ReconfigureAnyTime,
    /// The unattach is offered when the Equipment is not attached (wrong, CR
    /// 702.151a).
    ReconfigureUnattachAlways,
    /// A reconfigure Equipment is still a creature while attached (wrong, CR
    /// 702.151b).
    ReconfigureKeepsCreature,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const TRANSMUTE: &str = "a-real-transmute-card-discards-itself-to-find-a-card-of-the-same-mana-value";
const RECOVER: &str = "a-real-recover-card-pays-to-return-or-is-exiled-when-your-creature-dies";
const RECOVER_LIFE: &str = "a-real-recover-card-pays-half-your-life-to-return-or-is-exiled";
const TRANSFIGURE: &str =
    "a-real-transfigure-creature-sacrifices-itself-to-find-a-creature-of-the-same-mana-value";

const FORECAST: &str =
    "a-real-forecast-card-is-revealed-from-hand-in-its-owners-upkeep-once-each-turn";
const RECONFIGURE: &str =
    "a-real-reconfigure-equipment-attaches-and-is-not-a-creature-while-attached";
const RECONFIGURE_TIMING: &str = "a-real-reconfigure-equipment-is-offered-only-as-a-sorcery";
const FORECAST_TIMING: &str = "a-real-forecast-card-is-not-offered-outside-its-owners-upkeep";

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TransmuteFindsLowerValues, &["702.53a"], &[TRANSMUTE]),
    (M::TransmuteKeepsOrder, &["702.53a"], &[TRANSMUTE]),
    (M::TransmuteAnyTime, &["702.53a"], &[TRANSMUTE]),
    (M::RecoverAnyOwner, &["702.59a"], &[RECOVER]),
    (M::RecoverUnpaidStays, &["702.59a"], &[RECOVER]),
    (M::RecoverNoPayment, &["702.59a"], &[RECOVER, RECOVER_LIFE]),
    (M::TransfigureKeepsPermanent, &["702.71a"], &[TRANSFIGURE]),
    (M::TransfigureFindsLowerValues, &["702.71a"], &[TRANSFIGURE]),
    (M::TransfigureFindsAnyCard, &["702.71a"], &[TRANSFIGURE]),
    (M::TransfigureKeepsOrder, &["702.71a"], &[TRANSFIGURE]),
    (M::TransfigureAnyTime, &["702.71a"], &[TRANSFIGURE]),
    (M::ForecastAnyTime, &["702.57b"], &[FORECAST_TIMING]),
    (M::ForecastEveryTime, &["702.57b"], &[FORECAST]),
    (M::ReconfigureAttachesItself, &["702.151a"], &[RECONFIGURE]),
    (M::ReconfigureAnyTime, &["702.151a"], &[RECONFIGURE_TIMING]),
    (M::ReconfigureUnattachAlways, &["702.151a"], &[RECONFIGURE]),
    (M::ReconfigureKeepsCreature, &["702.151b"], &[RECONFIGURE]),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TransmuteFindsLowerValues, "gx-front::lower::mech::kw3::transmute"),
    (M::TransmuteKeepsOrder, "gx-front::lower::mech::kw3::transmute"),
    (M::TransmuteAnyTime, "gx-front::lower::mech::kw3::transmute"),
    (M::RecoverAnyOwner, "gx-front::lower::mech::kw3::recover"),
    (M::RecoverUnpaidStays, "gx-front::lower::mech::kw3::recover"),
    (M::RecoverNoPayment, "gx-front::lower::mech::kw3::recover"),
    (M::TransfigureKeepsPermanent, "gx-front::lower::mech::kw3::transfigure"),
    (M::TransfigureFindsLowerValues, "gx-front::lower::mech::kw3::transfigure"),
    (M::TransfigureFindsAnyCard, "gx-front::lower::mech::kw3::transfigure"),
    (M::TransfigureKeepsOrder, "gx-front::lower::mech::kw3::transfigure"),
    (M::TransfigureAnyTime, "gx-front::lower::mech::kw3::transfigure"),
    (M::ForecastAnyTime, "gx-front::lower::lanes::forecast"),
    (M::ForecastEveryTime, "gx-front::lower::lanes::forecast"),
    (M::ReconfigureAttachesItself, "gx-compile::mech::reconfigure"),
    (M::ReconfigureAnyTime, "gx-compile::mech::reconfigure"),
    (M::ReconfigureUnattachAlways, "gx-compile::mech::reconfigure"),
    (M::ReconfigureKeepsCreature, "gx-compile::mech::reconfigure"),
];

/// The wrong-lowering toggle a variant turns on while the oracle card table is
/// built.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::TransmuteFindsLowerValues => "transmute-at-most",
        M::TransmuteKeepsOrder => "transmute-no-shuffle",
        M::TransmuteAnyTime => "transmute-any-time",
        M::RecoverAnyOwner => "recover-any-owner",
        M::RecoverUnpaidStays => "recover-unpaid-stays",
        M::RecoverNoPayment => "recover-no-payment",
        M::TransfigureKeepsPermanent => "transfigure-no-sacrifice",
        M::TransfigureFindsLowerValues => "transfigure-at-most",
        M::TransfigureFindsAnyCard => "transfigure-any-card",
        M::TransfigureKeepsOrder => "transfigure-no-shuffle",
        M::TransfigureAnyTime => "transfigure-any-time",
        M::ForecastAnyTime => "forecast-any-time",
        M::ForecastEveryTime => "forecast-every-time",
        M::ReconfigureAttachesItself => "reconfigure-attaches-itself",
        M::ReconfigureAnyTime => "reconfigure-any-time",
        M::ReconfigureUnattachAlways => "reconfigure-unattach-always",
        M::ReconfigureKeepsCreature => "reconfigure-keeps-creature",
    }
}
