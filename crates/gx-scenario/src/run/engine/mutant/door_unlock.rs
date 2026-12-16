// group: DoorUnlock + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::door_unlock`: engine points for the
//! unlocked designations of a Room, its unlock action and its door triggers
//! (CR 709.5c, 709.5d, 709.5e, 709.5h, 709.5i, 116.2m; docs/hld/16-scenarios.md).

group! {
    DoorUnlock;
    /// Unlocking a door writes no designation, so the Room shows no change (CR 709.5c).
    UnlockWritesNoDesignation,
    /// A Room whose half was cast enters with that door still locked (CR 709.5d).
    CastHalfEntersLocked,
    /// Unlocking a door pays no mana (CR 709.5e).
    UnlockCostUnpaid,
    /// A half whose door is already unlocked is offered again (CR 709.5e).
    UnlockOfferedWhenUnlocked,
    /// The unlock is offered at any time, whoever's turn and whatever is on
    /// the stack (CR 116.2m).
    UnlockAnyTime,
    /// A phased-out Room is offered an unlock (CR 702.26b).
    UnlockOfferedPhasedOut,
    /// A face-down Room is offered an unlock (CR 708.2a).
    UnlockOfferedFaceDown,
    /// A Room that enters uncast shows its halves, not its shared type line (CR 709.5).
    RoomUncastShowsHalves,
    /// A copy of a Room keeps the doors the Room had unlocked (CR 709.5b).
    RoomCopyKeepsDoors,
    /// A copy of a Room has the halves of its own card, not of the Room it
    /// copies: no door is offered (CR 709.5b, 709.5e).
    RoomCopyReadsOwnCard,
    /// A copy of a Room shows the shared type line whichever doors it has
    /// unlocked (CR 709.5b, 709.5c).
    RoomCopyShowsNoDoor,
    /// A copy of a Room unlocks a door and its copied half's unlock ability
    /// does not trigger (CR 709.5b, 709.5h).
    RoomCopyTriggerReadsOwnCard,
    /// A copy of a Room spell cast as a half enters with no door unlocked (CR 709.5b, 709.5d, 707.10).
    RoomSpellCopyEntersLocked,
    /// An effect that locks a door leaves it unlocked (CR 709.5g).
    DoorLockLeavesOpen,
    /// An effect that locks or unlocks takes the first door, unasked (CR 709.5g).
    DoorEffectFirstDoor,
    /// An effect that unlocks a door fits a door already unlocked (CR 709.5f).
    DoorUnlockFitsOpenDoor,
    /// A door is not the half that holds the ability: any unlock fires every half's rows (CR 709.5j).
    RoomDoorNotTheHalf,
    /// A Room that enters with its cast half's door unlocked triggers nothing
    /// for that door (CR 709.5h).
    UnlockTriggerSkippedOnEntry,
    /// A Room that becomes fully unlocked triggers nothing (CR 709.5i).
    FullyUnlockNever,
    /// A permanent hears only its own Room become fully unlocked, never another's (CR 709.5i).
    FullyUnlockHeardByNone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::UnlockWritesNoDesignation, "unlock-writes-no-designation"),
    (M::CastHalfEntersLocked, "cast-half-enters-locked"),
    (M::UnlockCostUnpaid, "unlock-cost-unpaid"),
    (M::UnlockOfferedWhenUnlocked, "unlock-offered-when-unlocked"),
    (M::UnlockAnyTime, "unlock-any-time"),
    (M::RoomUncastShowsHalves, "room-uncast-shows-halves"),
    (M::RoomDoorNotTheHalf, "room-door-not-the-half"),
    (M::RoomSpellCopyEntersLocked, "room-spell-copy-enters-locked"),
    (M::RoomCopyKeepsDoors, "room-copy-keeps-doors"),
    (M::RoomCopyReadsOwnCard, "room-copy-reads-own-card"),
    (M::RoomCopyShowsNoDoor, "room-copy-shows-no-door"),
    (M::RoomCopyTriggerReadsOwnCard, "room-copy-trigger-reads-own-card"),
    (M::DoorLockLeavesOpen, "door-lock-leaves-open"),
    (M::DoorEffectFirstDoor, "door-effect-first-door"),
    (M::DoorUnlockFitsOpenDoor, "door-unlock-fits-open-door"),
    (M::UnlockOfferedPhasedOut, "unlock-offered-phased-out"),
    (M::UnlockOfferedFaceDown, "unlock-offered-face-down"),
    (M::UnlockTriggerSkippedOnEntry, "unlock-trigger-skipped-on-entry"),
    (M::FullyUnlockNever, "fully-unlock-never"),
    (M::FullyUnlockHeardByNone, "fully-unlock-heard-by-none"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UnlockWritesNoDesignation,
        &["709.5c"],
        &["an-unlocked-door-is-a-designation-the-room-shows"],
    ),
    (
        M::CastHalfEntersLocked,
        &["709.5d"],
        &["a-room-enters-with-the-door-of-the-half-cast-unlocked"],
    ),
    (
        M::UnlockCostUnpaid,
        &["709.5e"],
        &["a-locked-half-is-unlocked-by-paying-its-cost-as-a-special-action"],
    ),
    (
        M::UnlockOfferedWhenUnlocked,
        &["709.5e"],
        &["a-locked-half-is-unlocked-by-paying-its-cost-as-a-special-action"],
    ),
    (
        M::UnlockAnyTime,
        &["116.2m"],
        &["an-unlock-waits-for-its-controllers-main-phase-and-an-empty-stack"],
    ),
    (
        M::RoomUncastShowsHalves,
        &["709.5"],
        &["a-real-room-that-enters-uncast-has-only-its-shared-type-line"],
    ),
    (
        M::RoomCopyKeepsDoors,
        &["709.5b"],
        &["a-copy-of-a-real-room-has-both-halves-and-no-door-unlocked"],
    ),
    (
        M::RoomCopyReadsOwnCard,
        &["709.5e"],
        &["a-clone-of-a-room-is-offered-its-doors-and-shows-the-half-unlocked"],
    ),
    (
        M::RoomCopyShowsNoDoor,
        &["709.5c"],
        &["a-permanent-that-becomes-a-copy-of-a-room-has-its-halves-and-no-door"],
    ),
    (
        M::RoomCopyTriggerReadsOwnCard,
        &["709.5h"],
        &["a-clone-of-a-room-is-offered-its-doors-and-shows-the-half-unlocked"],
    ),
    (
        M::RoomSpellCopyEntersLocked,
        &["709.5d"],
        &["a-copy-of-a-room-spell-cast-as-a-half-enters-with-that-door-unlocked"],
    ),
    (
        M::DoorLockLeavesOpen,
        &["709.5g"],
        &["an-effect-that-locks-or-unlocks-a-door-lets-its-controller-pick-the-door"],
    ),
    (
        M::DoorEffectFirstDoor,
        &["709.5g"],
        &[
            "an-effect-that-locks-or-unlocks-a-door-lets-its-controller-pick-the-door",
            "an-effect-unlocks-a-door-of-a-room-another-effect-copied",
        ],
    ),
    (
        M::DoorUnlockFitsOpenDoor,
        &["709.5f"],
        &["an-effect-that-unlocks-a-door-takes-the-only-locked-one"],
    ),
    (
        M::RoomDoorNotTheHalf,
        &["709.5j"],
        &["a-real-rooms-door-trigger-is-the-half-that-holds-it"],
    ),
    (
        M::UnlockOfferedPhasedOut,
        &["709.5e"],
        &["a-phased-out-or-face-down-room-offers-no-door-to-unlock"],
    ),
    (
        M::UnlockOfferedFaceDown,
        &["709.5e"],
        &["a-phased-out-or-face-down-room-offers-no-door-to-unlock"],
    ),
    (
        M::UnlockTriggerSkippedOnEntry,
        &["709.5h"],
        &["a-room-triggers-as-a-door-unlocks-and-when-it-is-fully-unlocked"],
    ),
    (
        M::FullyUnlockNever,
        &["709.5i"],
        &["a-room-triggers-as-a-door-unlocks-and-when-it-is-fully-unlocked"],
    ),
    (
        M::FullyUnlockHeardByNone,
        &["709.5i"],
        &["a-permanent-hears-another-room-become-fully-unlocked"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UnlockWritesNoDesignation, "gx-state::event::emit::faces"),
    (M::CastHalfEntersLocked, "gx-state::event::emit::faces"),
    (M::UnlockCostUnpaid, "gx-core::control::special::room"),
    (M::UnlockOfferedWhenUnlocked, "gx-core::control::special::room"),
    (M::UnlockAnyTime, "gx-core::control::special::room"),
    (M::RoomUncastShowsHalves, "gx-core::act::entering::room"),
    (M::RoomDoorNotTheHalf, "gx-core::trigger::door"),
    (M::RoomCopyKeepsDoors, "gx-core::exec::faces"),
    (M::RoomCopyReadsOwnCard, "gx-core::exec::faces"),
    (M::RoomCopyShowsNoDoor, "gx-view::chars::copy"),
    (M::RoomCopyTriggerReadsOwnCard, "gx-core::trigger::door"),
    (M::DoorLockLeavesOpen, "gx-state::event::emit::faces"),
    (M::DoorEffectFirstDoor, "gx-core::exec::faces"),
    (M::DoorUnlockFitsOpenDoor, "gx-core::exec::faces"),
    (M::RoomSpellCopyEntersLocked, "gx-state::event::emit::faces"),
    (M::UnlockOfferedPhasedOut, "gx-core::control::special::room"),
    (M::UnlockOfferedFaceDown, "gx-core::control::special::room"),
    (M::UnlockTriggerSkippedOnEntry, "gx-core::trigger::door"),
    (M::FullyUnlockNever, "gx-core::trigger::door"),
    (M::FullyUnlockHeardByNone, "gx-core::trigger::door"),
];
