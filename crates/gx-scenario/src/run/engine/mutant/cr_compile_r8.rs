//! `gx-scenario::run::engine::mutant::cr_compile_r8`: wrong lowerings for the
//! rules chunk r8 (CR 719.1). A variant is a one-line wrong branch in
//! `gx-front` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it).

group! {
    CrCompileR8;
    /// The lowering reads a Prototype card as a normal one, so the real-card
    /// program serves no prototyped face and the prototyped cast is never
    /// offered (CR 719.1).
    PrototypeLowersAsNormal,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PrototypeLowersAsNormal,
    &["719.1"],
    &["a-real-prototype-card-casts-prototyped"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::PrototypeLowersAsNormal, "gx-front::lower")];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PrototypeLowersAsNormal => "prototype-lowers-as-normal",
    }
}
