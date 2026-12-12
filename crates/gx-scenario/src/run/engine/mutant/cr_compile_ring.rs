// group: CrCompileRing + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_ring`: wrong compiles of the
//! Ring tempting its controller on real cards (CR 701.54a), a branch behind
//! `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompileRing;
    /// The Ring-bearer's legendary part carries no marker, so choosing a new
    /// Ring-bearer never ends the old designation (wrong, CR 701.54a).
    RingTemptRealKeepsOldBearer,
}

const REPLACES: &str = "a-real-ring-tempt-replaces-the-bearer-and-loots-on-attack";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::RingTemptRealKeepsOldBearer, &["701.54a"], &[REPLACES]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::RingTemptRealKeepsOldBearer, "gx-compile::effects"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::RingTemptRealKeepsOldBearer => "ring-tempt-real-keeps-old-bearer",
    }
}
