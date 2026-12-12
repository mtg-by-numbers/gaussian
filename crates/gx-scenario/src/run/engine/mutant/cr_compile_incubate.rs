// group: CrCompileIncubate + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_incubate`: wrong lowerings of
//! "incubate N" (CR 701.53a, 111.10i), each a branch in `gx-front` behind
//! `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompileIncubate;
    /// The Incubator token has one face only (wrong, CR 111.10i).
    IncubatorOneFace,
    /// The token is the ability controller's, not the incubating player's
    /// (wrong, CR 701.53a).
    CasterGetsIncubator,
    /// No +1/+1 counters are put on the token (wrong, CR 701.53a).
    IncubatorNoCounters,
}

const THREE: &str = "a-real-incubate-3-makes-a-token-that-turns-into-a-3-3";
const ZERO: &str = "a-real-incubate-0-makes-a-token-with-no-counters-that-dies-when-turned";
const OTHER: &str = "a-real-incubate-for-the-controller-of-the-exiled-permanent";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::IncubatorOneFace,
        &["111.10i", "701.53a"],
        &[THREE, ZERO],
    ),
    (
        M::CasterGetsIncubator,
        &["701.53a"],
        &[OTHER],
    ),
    (
        M::IncubatorNoCounters,
        &["701.53", "701.53a"],
        &[THREE, OTHER],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::IncubatorOneFace, "gx-front::lower::tokens"),
    (M::CasterGetsIncubator, "gx-front::lower::tokens"),
    (M::IncubatorNoCounters, "gx-front::lower::tokens"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::IncubatorOneFace => "incubate-token-one-face",
        M::CasterGetsIncubator => "incubate-for-the-caster",
        M::IncubatorNoCounters => "incubate-counters-lost",
    }
}
