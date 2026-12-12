// group: EngKickEntry + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_kick_entry`: the engine point for an
//! entry counted by times kicked (CR 702.33d, 614.1c). A variant is a one-line
//! wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngKickEntry;
    /// A permanent that enters with a counter for each time it was kicked gets
    /// one counter however often it was kicked.
    KickEntryOne,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::KickEntryOne, "kick-entry-one")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::KickEntryOne,
    &["702.33d"],
    &["a-real-multikicker-creature-enters-with-a-counter-for-each-kick"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::KickEntryOne, "gx-core::act::entering")];
