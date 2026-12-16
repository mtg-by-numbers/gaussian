// group: CrCompileManifest + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_manifest`: wrong compiles of
//! manifest, cloak and manifest dread (CR 701.40a, 701.40e, 608.2h), each a
//! branch in `gx-compile` behind `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompileManifest;
    /// The ability's controller manifests, not the player the card names
    /// (wrong, CR 701.40a).
    ManifestByTheCaster,
    /// A number of cards to manifest is ignored: one card is taken (wrong,
    /// CR 701.40e).
    ManifestCountIgnored,
    /// "That creature", read after a manifest, is the ability's own source, so
    /// the counter lands on it and not on the face-down creature (wrong, CR
    /// 701.62a, 608.2c).
    ManifestedObjectIsTheSource,
}

const EXILER: &str = "a-real-exile-spell-has-the-creatures-controller-manifest";
const TWO: &str = "a-real-manifest-spell-takes-two-cards-one-at-a-time";
const SURGE: &str = "a-real-manifest-spell-puts-its-counters-on-the-card-it-manifested";
const ROOM: &str = "a-real-rooms-door-trigger-puts-a-counter-on-the-creature-it-manifested";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ManifestByTheCaster, &["701.40a"], &[EXILER]),
    (M::ManifestCountIgnored, &["701.40e"], &[TWO]),
    (M::ManifestedObjectIsTheSource, &["701.62a", "701.40a"], &[ROOM, SURGE]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::ManifestByTheCaster, "gx-compile::routine::keyword_act"),
    (M::ManifestCountIgnored, "gx-compile::routine::keyword_act"),
    (M::ManifestedObjectIsTheSource, "gx-compile::routine::regs"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ManifestByTheCaster => "manifest-by-the-caster",
        M::ManifestCountIgnored => "manifest-count-ignored",
        M::ManifestedObjectIsTheSource => "manifested-object-is-the-source",
    }
}
