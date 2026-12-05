//! `gx-scenario::run::engine::mutant::cr_compile_kw2b`: wrong compiles of the dies
//! and enters keywords (Afterlife, Soulshift, Living weapon). A variant is a
//! one-line wrong branch in `gx-front` behind `toggle::on("name")`, turned on
//! while the scenario's `oracle` card table is built ([`toggle`] names it).

group! {
    CrCompileKw2b;
    /// The Afterlife Spirit tokens are made without flying (wrong, CR 702.135a).
    AfterlifeTokenNoFlying,
    /// Soulshift N offers Spirit cards of mana value N + 1 or less (wrong, CR
    /// 702.46a).
    SoulshiftBoundOneOver,
    /// Living weapon creates the Germ but never attaches the Equipment (wrong,
    /// CR 702.92a).
    LivingWeaponAttachDropped,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenario that
/// reads the card it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AfterlifeTokenNoFlying,
        &["702.135a"],
        &["a-dying-afterlife-creature-leaves-flying-spirits"],
    ),
    (
        M::SoulshiftBoundOneOver,
        &["702.46a"],
        &["a-dying-soulshift-creature-returns-a-spirit-card"],
    ),
    (
        M::LivingWeaponAttachDropped,
        &["702.92", "702.92a"],
        &["a-living-weapon-equipment-attaches-to-its-germ"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AfterlifeTokenNoFlying, "gx-front::lower::mech"),
    (M::SoulshiftBoundOneOver, "gx-front::lower::mech"),
    (M::LivingWeaponAttachDropped, "gx-front::lower::mech"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AfterlifeTokenNoFlying => "afterlife-token-no-flying",
        M::SoulshiftBoundOneOver => "soulshift-bound-one-over",
        M::LivingWeaponAttachDropped => "living-weapon-attach-dropped",
    }
}
