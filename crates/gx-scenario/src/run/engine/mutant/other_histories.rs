// group: OtherHistories + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::other_histories`: a wrong reading of what a creature was
//! as it died this turn (CR 700.9): an engine point.

group! {
    OtherHistories;
    /// Every creature that dies was modified (CR 700.9).
    DeadWasModified,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::DeadWasModified, "dead-creature-was-modified")];

/// No variant is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped variants: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DeadWasModified,
    &["603.4"],
    &["a-real-class-hears-no-plain-creature-and-none-of-another-player"],
)];

/// The module each variant breaks.
pub const HOMES: &[(M, &str)] = &[(M::DeadWasModified, "gx-core::act::tally::worn")];
