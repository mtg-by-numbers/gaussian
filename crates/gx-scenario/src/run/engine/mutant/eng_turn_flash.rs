// group: EngTurnFlash + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_turn_flash`: engine points for the
//! flash an effect gives a seat for the turn (CR 601.3e, 611.2a). A variant is a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns
//! the `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngTurnFlash;
    /// The flash the effect gave is never read (wrong, CR 601.3e).
    TurnFlashIgnored,
    /// A grant for spells of one type covers every spell (wrong, CR 601.3e).
    TurnFlashAnyType,
    /// Only a permanent's rule opens a listing's shut window, so a grant whose
    /// source has left is never read there (wrong, CR 601.3e, 611.2a).
    ShutWindowNeedsAPermanent,
    /// The flash an effect gives a card off the battlefield is never read (wrong, CR 702.8a).
    GivenFlashUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TurnFlashIgnored, "turn-flash-ignored"),
    (M::TurnFlashAnyType, "turn-flash-any-type"),
    (M::ShutWindowNeedsAPermanent, "turn-flash-needs-a-permanent"),
    (M::GivenFlashUnread, "given-flash-unread"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const FLASH: &str = "a-real-land-gives-its-controller-flash-for-the-turn";
const TYPED: &str = "a-real-land-gives-creature-spells-flash-for-the-turn";
const SPENT: &str = "a-real-sacrificed-land-gives-flash-to-a-hybrid-creature-in-the-upkeep";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TurnFlashIgnored, &["601.3e"], &[FLASH, TYPED]),
    (M::TurnFlashAnyType, &["601.3e"], &[TYPED]),
    (M::ShutWindowNeedsAPermanent, &["601.3e"], &[SPENT]),
    (
        M::GivenFlashUnread,
        &["601.3"],
        &["a-real-creature-keeps-opponents-to-the-time-of-a-sorcery"],
    ),
    (
        M::GivenFlashUnread,
        &["702.62a"],
        &["a-real-creature-card-with-flash-by-a-static-is-suspended-at-instant-speed"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TurnFlashIgnored, "gx-core::control::cast"),
    (M::TurnFlashAnyType, "gx-core::control::cast"),
    (M::ShutWindowNeedsAPermanent, "gx-core::control::cast"),
    (M::GivenFlashUnread, "gx-core::control::cast"),
];
