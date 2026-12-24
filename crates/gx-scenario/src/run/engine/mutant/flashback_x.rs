// group: FlashbackX + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::flashback_x`: a wrong engine for the X of a spell cast from
//! a graveyard or from exile for a cost without `{X}` (CR 107.3b, 118.9). The engine point is a
//! cold `gx_state::mutant::on` point in `gx-core`. Debug builds only.

group! {
    FlashbackX;
    /// X is announced, and paid, for a cost without `{X}` (wrong, CR 107.3b).
    YardCostAnnouncesX,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::YardCostAnnouncesX, "yard-cost-announces-x")];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::YardCostAnnouncesX,
        &["107.3b"],
        &["a-real-flashback-cost-without-x-asks-for-no-x"],
    ),
    (
        M::YardCostAnnouncesX,
        &["601.3a"],
        &["a-real-ban-on-cheap-spells-covers-a-flashback-cast-whose-x-is-0"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::YardCostAnnouncesX, "gx-core::control::cast::origin")];
