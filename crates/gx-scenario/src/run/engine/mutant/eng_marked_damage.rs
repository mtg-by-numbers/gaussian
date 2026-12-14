// group: EngMarkedDamage + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_marked_damage`: engine points for the
//! damage an effect marked on an object, read by "damage dealt this way"
//! (CR 608.2c, 120.3e). A variant is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    EngMarkedDamage;
    /// The damage marked on an object reads as none, so "damage dealt this way"
    /// to a creature is 0 (CR 120.3e).
    MarkedDamageUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::MarkedDamageUnread, "marked-damage-unread")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::MarkedDamageUnread,
    &["120.4"],
    &["a-real-sorcery-gains-life-equal-to-the-damage-it-dealt-to-a-creature"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::MarkedDamageUnread, "gx-core::exec::each")];
