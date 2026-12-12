// group: EngVenture + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_venture`: engine points for `VENTURE`
//! (CR 309, 701.49), each a one-line wrong branch in `gx-core::exec::venture`
//! behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points").

group! {
    EngVenture;
    /// The marker moves two rooms: past the room an arrow leads to, along its
    /// first arrow (CR 701.49b).
    VentureSkipsRoom,
    /// A venture asks even when the room has one arrow or one dungeon is on
    /// offer (CR 101.3, 701.49b).
    VentureAlwaysAsks,
    /// The dungeon a seat finishes is found by its card alone, so it can be the
    /// object of another seat that holds the same dungeon (CR 309.2b, 701.49c).
    DungeonShared,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::VentureSkipsRoom, "venture-skips-room"),
    (M::VentureAlwaysAsks, "venture-always-asks"),
    (M::DungeonShared, "dungeon-shared"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::VentureSkipsRoom,
        &["701.49b"],
        &["a-venture-along-a-single-arrow-asks-nothing"],
    ),
    (
        M::VentureAlwaysAsks,
        &["701.49b", "101.3"],
        &["a-venture-along-a-single-arrow-asks-nothing"],
    ),
    (
        M::DungeonShared,
        &["701.49c", "309.2b"],
        &["each-player-holds-a-dungeon-of-their-own"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::VentureSkipsRoom, "gx-core::exec::venture"),
    (M::VentureAlwaysAsks, "gx-core::exec::venture"),
    (M::DungeonShared, "gx-core::exec::venture"),
];
