// group: EngEventObject + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_event_object`: the engine point of
//! "each other creature than the one the event names" (CR 603.2, 608.2h). A
//! variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngEventObject;
    /// A routine's filter reads no object for the triggering event: "other than
    /// the event's creature" holds for the event's creature too (wrong, CR
    /// 603.2, 608.2h).
    EventObjectUnread,
    /// A pick a trigger's routine poses reads no object for the triggering
    /// event: "a permanent other than the event's creature" offers the
    /// event's creature too (wrong, CR 701.21a, 603.2, 608.2h).
    EventObjectUnreadPick,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EventObjectUnread, "event-object-unread"),
    (M::EventObjectUnreadPick, "event-object-unread-pick"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EventObjectUnread,
        &["508.1b", "608.2h"],
        &["a-real-aura-pumps-each-other-attacker-of-your-opponents-not-the-enchanted-one"],
    ),
    (
        M::EventObjectUnreadPick,
        &["701.21a"],
        &["a-real-equipment-attack-trigger-sacrifice-offers-neither-the-equipped-attacker-nor-itself"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EventObjectUnread, "gx-core::exec"),
    (M::EventObjectUnreadPick, "gx-core::filter_cx"),
];
