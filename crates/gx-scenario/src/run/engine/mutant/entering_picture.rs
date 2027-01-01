// group: EnteringPicture + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::entering_picture`: the engine points for what an entering permanent is
//! read as by the effects that test it (`gx-core::act::entering`; CR 614.12, 708.2a, 707.2). Each variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS`
//! name on for each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EnteringPicture;
    /// A permanent entering face down is read by its profile's types alone: not as a permanent on the
    /// battlefield, and without the effects there (wrong, CR 614.12, 708.2a).
    FaceDownEntryTypesOnly,
    /// A permanent entering as a copy of a face-down one is read as its own printed face
    /// (wrong, CR 614.12, 707.2).
    CopyOfFaceDownUnread,
    /// The effect of an Aura attached to a player does not reach a permanent that enters under that
    /// player (wrong, CR 614.12, 303.4).
    PlayerHostUnreadOnEntry,
    /// An effect on what has counters does not see those a permanent enters with (wrong, CR 614.12).
    EntryCountersUnreadByAScope,
    /// A count of permanents with a counter finds none on any of them (wrong, CR 122.1, 614.12).
    CountedCountersUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FaceDownEntryTypesOnly, "entering-face-down-types-only"),
    (M::CopyOfFaceDownUnread, "entering-copy-of-face-down-unread"),
    (M::PlayerHostUnreadOnEntry, "entering-player-host-unread"),
    (M::EntryCountersUnreadByAScope, "entering-counters-unread-by-a-scope"),
    (M::CountedCountersUnread, "counted-counters-unread"),
];

/// No engine point here is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// The claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FaceDownEntryTypesOnly,
        &["614.12"],
        &[
            "a-card-manifested-enters-tapped-as-a-creature-of-an-opponent",
            "a-creature-spell-cast-face-down-enters-tapped-as-a-creature-of-an-opponent",
            "a-face-down-creature-gets-the-counter-for-a-type-an-effect-gives-it",
        ],
    ),
    (
        M::CopyOfFaceDownUnread,
        &["614.12"],
        &["a-copy-of-a-face-down-creature-gets-no-counter-for-the-copiers-own-type"],
    ),
    (
        M::PlayerHostUnreadOnEntry,
        &["614.12"],
        &["a-creature-that-loses-its-types-under-its-new-controller-gets-no-counter-for-one"],
    ),
    (
        M::EntryCountersUnreadByAScope,
        &["614.12"],
        &["a-planeswalker-that-enters-as-a-creature-has-its-counters-and-no-trigger"],
    ),
    (
        M::CountedCountersUnread,
        &["614.12"],
        &["a-real-creature-enters-with-a-counter-for-each-creature-with-one"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FaceDownEntryTypesOnly, "gx-core::act::entering::grant"),
    (M::CopyOfFaceDownUnread, "gx-core::act::entering::grant"),
    (M::PlayerHostUnreadOnEntry, "gx-core::act::entering::remove_all"),
    (M::EntryCountersUnreadByAScope, "gx-core::act::entering::remove_all"),
    (M::CountedCountersUnread, "gx-core::trigger::cond"),
];
