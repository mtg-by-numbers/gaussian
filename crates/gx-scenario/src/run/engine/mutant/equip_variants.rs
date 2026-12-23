// group: EquipVariants + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::equip_variants`: the wrong compiles of
//! an equip with a limit on its target or a cost past plain mana (CR 702.6a,
//! 702.6c), and of an Equipment without an equip ability (CR 301.5). A variant is a one-line wrong branch in `gx-compile` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table is
//! built ([`toggle`] names it).

group! {
    EquipVariants;
    /// The limit on an equip's target is dropped: any creature its controller
    /// controls may be equipped (wrong, CR 702.6a, 702.6c).
    EquipLimitIgnored,
    /// The limit on an equip's target is the Equipment's own attachment test:
    /// it falls off once its creature no longer has the quality (wrong,
    /// CR 702.6c).
    EquipFallsOffWithoutTheQuality,
    /// A card is an Equipment only when it has an equip ability, so one that
    /// another ability attaches is attached to nothing (wrong, CR 301.5).
    EquipmentOnlyWithAnEquipAbility,
}

const LIMIT: &str = "an-equip-with-a-limit-offers-only-a-creature-with-the-quality";
const KEPT: &str = "an-equipment-stays-attached-when-its-creature-loses-the-equip-quality";
const CLOAKED: &str = "a-real-equipment-without-equip-is-attached-to-the-card-it-cloaks";
const THEIRS: &str = "a-real-equipment-without-equip-is-attached-to-an-opponents-creature";

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::EquipLimitIgnored, &["702.6c"], &[LIMIT]),
    (M::EquipFallsOffWithoutTheQuality, &["702.6c"], &[KEPT]),
    (
        M::EquipmentOnlyWithAnEquipAbility,
        &["301.5"],
        &[CLOAKED, THEIRS],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EquipLimitIgnored, "gx-compile::mech"),
    (M::EquipFallsOffWithoutTheQuality, "gx-compile::mech"),
    (M::EquipmentOnlyWithAnEquipAbility, "gx-compile::mech"),
    (M::EquipmentOnlyWithAnEquipAbility, "gx-core::exec"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::EquipLimitIgnored => "equip-limit-ignored",
        M::EquipFallsOffWithoutTheQuality => "equip-falls-off-without-the-quality",
        M::EquipmentOnlyWithAnEquipAbility => "equipment-only-with-an-equip-ability",
    }
}
