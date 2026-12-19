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
    /// A dungeon in the command zone has no functioning abilities, so a room
    /// entered triggers nothing (CR 309.4).
    DungeonInert,
    /// A seat's room move triggers the room ability of every seat's dungeon
    /// (CR 309.4c).
    RoomTriggersEverySeat,
    /// A dungeon whose marker is on the bottom room is removed while a room
    /// ability of it is still on the stack (CR 704.5t).
    DungeonRemovedBeforeAbility,
    /// A completed dungeon is not added to its owner's completed count
    /// (CR 309.7, 701.49c).
    CompletedNotCounted,
    /// A dungeon left by a venture from its bottom room is not added to its
    /// owner's completed count (CR 701.49c, 309.7).
    VentureCompletedNotCounted,
    /// A venture that names a dungeon offers the dungeons a free venture
    /// offers, never the one named (CR 701.49d).
    VentureIgnoresName,
    /// The player who takes the initiative does not venture (CR 727.2).
    InitiativeTakenNoVenture,
    /// The active seat ventures at its upkeep whether or not it has the
    /// initiative (CR 727.2).
    InitiativeUpkeepAnySeat,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::VentureSkipsRoom, "venture-skips-room"),
    (M::VentureAlwaysAsks, "venture-always-asks"),
    (M::DungeonShared, "dungeon-shared"),
    (M::DungeonInert, "dungeon-inert"),
    (M::RoomTriggersEverySeat, "room-triggers-every-seat"),
    (M::DungeonRemovedBeforeAbility, "dungeon-removed-before-ability"),
    (M::CompletedNotCounted, "completed-not-counted"),
    (M::VentureCompletedNotCounted, "venture-completed-not-counted"),
    (M::VentureIgnoresName, "venture-ignores-name"),
    (M::InitiativeTakenNoVenture, "initiative-taken-no-venture"),
    (M::InitiativeUpkeepAnySeat, "initiative-upkeep-any-seat"),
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
    (
        M::DungeonInert,
        &["309.4"],
        &["a-room-entered-triggers-its-ability-for-its-owner-alone"],
    ),
    (
        M::RoomTriggersEverySeat,
        &["309.4c"],
        &["a-room-entered-triggers-its-ability-for-its-owner-alone"],
    ),
    (
        M::DungeonRemovedBeforeAbility,
        &["704.5t"],
        &["a-dungeon-on-its-bottom-room-completes-once-its-ability-is-gone"],
    ),
    (
        M::DungeonRemovedBeforeAbility,
        &["309.6"],
        &["a-dungeon-on-its-bottom-room-completes-once-its-ability-is-gone"],
    ),
    (
        M::CompletedNotCounted,
        &["309.7"],
        &["a-dungeon-on-its-bottom-room-completes-once-its-ability-is-gone"],
    ),
    (
        M::VentureCompletedNotCounted,
        &["701.49c", "309.7"],
        &[
            "a-venture-from-the-bottom-room-starts-a-new-dungeon",
            "a-completed-dungeon-is-read-by-the-seats-completed-count",
        ],
    ),
    (
        M::VentureIgnoresName,
        &["701.49d"],
        &["a-venture-that-names-a-dungeon-begins-only-that-one"],
    ),
    (
        M::InitiativeTakenNoVenture,
        &["727.5"],
        &["a-player-taking-the-initiative-ventures-into-the-named-dungeon"],
    ),
    (
        M::InitiativeUpkeepAnySeat,
        &["503.1a"],
        &["the-initiative-holder-ventures-at-its-upkeep-alone"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::VentureSkipsRoom, "gx-core::exec::venture"),
    (M::VentureAlwaysAsks, "gx-core::exec::venture"),
    (M::DungeonShared, "gx-core::exec::venture"),
    (M::DungeonInert, "gx-view::emblem"),
    (M::RoomTriggersEverySeat, "gx-core::trigger::room"),
    (M::DungeonRemovedBeforeAbility, "gx-core::control::sba"),
    (M::CompletedNotCounted, "gx-core::control::sba::board"),
    (M::VentureCompletedNotCounted, "gx-core::exec::venture"),
    (M::VentureIgnoresName, "gx-core::exec::venture"),
    (M::InitiativeTakenNoVenture, "gx-core::trigger::initiative"),
    (M::InitiativeUpkeepAnySeat, "gx-core::trigger::initiative"),
];
