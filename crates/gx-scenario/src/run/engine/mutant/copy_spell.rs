// group: CopySpell + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::copy_spell`: the wrong engines of a
//! card that copies a spell (CR 707.10, 707.10c, 112.2): one wrong compile
//! ([`toggle`]) and two engine points ([`POINTS`], debug builds only).

group! {
    CopySpell;
    /// The copy is the spell's controller's, not the named player's (CR 112.2).
    CopyBelongsToCaster,
    /// The copy keeps its targets and asks nothing (CR 707.10c).
    RetargetSkipped,
    /// The copy is counted as cast (CR 707.10).
    CopyCountedAsCast,
    /// The same-targets copy asks for new targets all the same (CR 707.10).
    SameCopyAsks,
}

const CAST: &str = "a-real-spell-copy-spell-is-not-cast-and-takes-a-new-target";
const SAME: &str = "a-copy-that-keeps-its-targets-asks-nothing";
const OTHER: &str = "a-real-spell-copy-is-controlled-by-the-one-who-copies-it";

/// The `gx_state::mutant::on` name of each engine point.
pub const POINTS: &[(M, &str)] = &[
    (M::RetargetSkipped, "copy-spell-keeps-targets"),
    (M::CopyCountedAsCast, "copy-spell-counts-as-cast"),
    (M::SameCopyAsks, "copy-same-targets-asks"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::CopyBelongsToCaster, &["707.10c"], &[OTHER]),
    (M::RetargetSkipped, &["707.10c"], &[CAST]),
    (M::CopyCountedAsCast, &["707.10"], &[CAST]),
    (M::SameCopyAsks, &["707.10"], &[SAME]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopyBelongsToCaster, "gx-compile::routine::copy_spell"),
    (M::RetargetSkipped, "gx-core::exec::faces"),
    (M::CopyCountedAsCast, "gx-core::exec::faces"),
    (M::SameCopyAsks, "gx-core::exec::faces"),
];

/// The wrong-compile toggle a variant turns on (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::CopyBelongsToCaster => Some("copy-spell-for-the-caster"),
        M::RetargetSkipped | M::CopyCountedAsCast | M::SameCopyAsks => None,
    }
}
