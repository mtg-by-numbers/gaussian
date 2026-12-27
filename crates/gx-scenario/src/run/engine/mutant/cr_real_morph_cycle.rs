// group: CrRealMorphCycle + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_real_morph_cycle`: a wrong engine of
//! its own for the morph ids shown on a real card (#4823). Each is a cold
//! `gx_state::mutant::on` point in `gx-core` or `gx-view`, compiled in a
//! debug build only.

group! {
    CrRealMorphCycle;
    /// A card face down keeps its printed mana value (CR 702.37c).
    HiddenKeepsManaValue,
    /// The face-down cast costs the printed mana cost, not {3} (CR 702.37c).
    MorphCastCostsPrinted,
    /// A card with no morph ability is offered a face-down cast (CR 702.37d).
    AnyCardCastsDown,
    /// A face-down card that is no creature never turns face up (CR 702.168d).
    NoncreatureStaysDown,
    /// A card in exile that a permission lets its controller cast is offered
    /// no face-down cast (CR 702.37c).
    ExilePermitNoFaceDown,
    /// A land card with morph or disguise is offered no face-down cast: the
    /// printed face's types judge it, not the face-down 2/2 creature
    /// (CR 702.168a, 708.4).
    LandRefusesFaceDown,
    /// A card face down in exile is a 2/2 creature card (CR 406.3a).
    HiddenInExileIsACreature,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HiddenKeepsManaValue, "face-down-keeps-mana-value"),
    (M::MorphCastCostsPrinted, "face-down-cast-costs-printed"),
    (M::AnyCardCastsDown, "face-down-cast-without-morph"),
    (M::NoncreatureStaysDown, "noncreature-morph-stays-down"),
    (M::ExilePermitNoFaceDown, "exile-permit-face-down-unoffered"),
    (M::LandRefusesFaceDown, "face-down-cast-refuses-land"),
    (
        M::HiddenInExileIsACreature,
        "face-down-in-exile-is-a-creature",
    ),
];

/// No row is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HiddenKeepsManaValue,
        &["702.37c"],
        &["a-real-morph-card-cast-face-down-is-a-nameless-two-two"],
    ),
    (
        M::MorphCastCostsPrinted,
        &["702.37c"],
        &["a-real-morph-card-cast-face-down-is-a-nameless-two-two"],
    ),
    (
        M::AnyCardCastsDown,
        &["702.37d"],
        &["only-a-morph-ability-casts-a-real-card-face-down"],
    ),
    (
        M::NoncreatureStaysDown,
        &["702.168d"],
        &["a-real-disguise-artifact-turns-face-up-for-its-disguise-cost"],
    ),
    (
        M::ExilePermitNoFaceDown,
        &["702.37c"],
        &["a-real-morph-card-exiled-by-impulse-is-cast-face-down"],
    ),
    (
        M::LandRefusesFaceDown,
        &["702.168a"],
        &["a-real-disguise-land-is-cast-face-down-and-turns-up-for-its-disguise-cost"],
    ),
    (
        M::HiddenInExileIsACreature,
        &["406.3a"],
        &["a-creature-card-foretold-is-no-creature-card-in-exile"],
    ),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::HiddenKeepsManaValue, "gx-core::control::cast"),
    (M::MorphCastCostsPrinted, "gx-core::control::cast"),
    (M::AnyCardCastsDown, "gx-core::control::cast"),
    (M::NoncreatureStaysDown, "gx-core::control::special"),
    (M::ExilePermitNoFaceDown, "gx-core::control::cast"),
    (M::LandRefusesFaceDown, "gx-core::control::cast"),
    (M::HiddenInExileIsACreature, "gx-view::chars::copy"),
];
