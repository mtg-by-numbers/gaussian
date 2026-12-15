// group: CrReal5 + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_real_5`: a wrong engine of its own for
//! ids of CR 702 (embalm, eternalize, partner, mentor) that a real card shows
//! (#4823; one id per kill). Each is an engine point behind
//! `gx_state::mutant::on("name")` (`POINTS`) or a compile toggle (`toggle`,
//! read by `cr_compile`'s `compile_toggle`). Debug builds only.

group! {
    CrReal5;
    /// An embalm token is not given the Zombie type (wrong, CR 702.128).
    EmbalmNoZombie,
    /// An eternalize token is white, as embalm's is (wrong, CR 702.129).
    EternalizeColourWhite,
    /// Mentor puts its counter on the mentor, not on its target (wrong, CR
    /// 702.134).
    MentorCounterOnSelf,
    /// A commander's tax counts the casts of both commanders (wrong, CR
    /// 702.124d).
    PartnerTaxPooled,
    /// A player with two commanders counts the casts of the first alone (wrong,
    /// CR 702.124).
    CommanderCastsFirstOnly,
    /// "Your commander" is the first commander only (wrong, CR 702.124e).
    LieutenantFirstCommanderOnly,
    /// Every creature is a Time Lord Doctor to a Doctor's companion (wrong, CR
    /// 702.124m).
    DoctorKindAnyCreature,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PartnerTaxPooled, "partner-tax-pooled"),
    (M::LieutenantFirstCommanderOnly, "second-commander-ignored"),
    (M::CommanderCastsFirstOnly, "commander-casts-first-only"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: the CR ids and the scenario stems each must kill
/// on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EmbalmNoZombie,
        &["702.128"],
        &["a-real-embalm-card-exiles-itself-and-makes-a-white-zombie-copy"],
    ),
    (
        M::EternalizeColourWhite,
        &["702.129"],
        &["a-real-eternalized-card-makes-a-black-four-four-zombie-copy"],
    ),
    (
        M::MentorCounterOnSelf,
        &["702.134"],
        &["a-real-mentor-creature-grows-a-lesser-attacker"],
    ),
    (
        M::PartnerTaxPooled,
        &["702.124d"],
        &["two-real-partner-commanders-each-keep-their-own-cast-count"],
    ),
    (
        M::CommanderCastsFirstOnly,
        &["702.124"],
        &["two-commanders-casts-are-added"],
    ),
    (
        M::LieutenantFirstCommanderOnly,
        &["702.124e"],
        &["a-lieutenant-sees-either-of-two-real-commanders"],
    ),
    (
        M::DoctorKindAnyCreature,
        &["702.124m"],
        &["a-real-doctors-companion-pairs-only-with-a-lone-time-lord-doctor"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EmbalmNoZombie, "gx-front::lower::mech"),
    (M::EternalizeColourWhite, "gx-front::lower::mech"),
    (M::MentorCounterOnSelf, "gx-front::lower::mech"),
    (M::PartnerTaxPooled, "gx-core::control"),
    (M::CommanderCastsFirstOnly, "gx-view::chars"),
    (M::LieutenantFirstCommanderOnly, "gx-view::chars"),
    (M::DoctorKindAnyCreature, "gx-compile::layout"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::EmbalmNoZombie => Some("embalm-no-zombie"),
        M::EternalizeColourWhite => Some("eternalize-colour-white"),
        M::MentorCounterOnSelf => Some("mentor-counter-on-self"),
        M::DoctorKindAnyCreature => Some("doctor-kind-any-creature"),
        _ => None,
    }
}
