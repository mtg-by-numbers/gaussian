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
}

const EXILER: &str = "a-real-exile-spell-has-the-creatures-controller-manifest";
const TWO: &str = "a-real-manifest-spell-takes-two-cards-one-at-a-time";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ManifestByTheCaster, &["701.40a"], &[EXILER]),
    (M::ManifestCountIgnored, &["701.40e"], &[TWO]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::ManifestByTheCaster, "gx-compile::routine::keyword_act"),
    (M::ManifestCountIgnored, "gx-compile::routine::keyword_act"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ManifestByTheCaster => "manifest-by-the-caster",
        M::ManifestCountIgnored => "manifest-count-ignored",
    }
}
