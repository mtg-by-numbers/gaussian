// group: EngHoneAttach + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_hone_attach`: the engine point for an
//! Equipment that has hone counters before it is attached (CR 122.1j, 301.5). The
//! wrong branch sits behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    EngHoneAttach;
    /// The layer index is made again when a counter is put, not when an Equipment with
    /// hone counters becomes attached, so the creature gets nothing (CR 122.1j).
    AttachUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::AttachUnread, "hone-attach-is-quiet")];

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AttachUnread,
    &["122.1j"],
    &["a-real-equipment-that-already-has-hone-counters-pumps-what-it-is-attached-to"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::AttachUnread, "gx-view::ce::quiet")];
