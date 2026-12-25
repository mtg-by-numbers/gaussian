// group: EngBlocking + HOMES + SCOPED + POINTS
//! Wrong engines for "creatures blocking" an object: the other side of a block pair (CR 509.1g).

group! {
    EngBlocking;
    /// A creature that blocks any attacker counts as blocking the named one (wrong, CR 509.1g).
    BlockingAnyAttacker,
    /// "Blocking it" is read as "blocked by it" (wrong, CR 509.1g, 509.1h).
    BlockingReadAsBlockedBy,
    /// A static ability does not see the creatures blocking its source (wrong, CR 611.3a).
    BlockingUnreadInStatics,
}

/// Engine point names.
pub const POINTS: &[(M, &str)] = &[
    (M::BlockingAnyAttacker, "blocking-any-attacker"),
    (M::BlockingReadAsBlockedBy, "blocking-read-as-blocked-by"),
    (M::BlockingUnreadInStatics, "blocking-unread-in-statics"),
];

/// No rule-wide mutants.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each kills.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BlockingAnyAttacker,
        &["509.1g"],
        &[
            "a-real-ability-targets-only-a-creature-blocking-its-source",
            "a-real-becomes-blocked-trigger-weakens-only-its-own-blockers",
        ],
    ),
    (
        M::BlockingReadAsBlockedBy,
        &["509.1g"],
        &[
            "a-real-trigger-counts-the-creatures-blocking-the-creature-it-is-about",
            "a-real-spell-returns-every-creature-paired-with-its-target",
        ],
    ),
    (
        M::BlockingUnreadInStatics,
        &["509.1g"],
        &["a-real-creature-gives-lifelink-to-what-blocks-it"],
    ),
];

/// Module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BlockingAnyAttacker, "gx-core::control::combat"),
    (M::BlockingReadAsBlockedBy, "gx-core::control::combat"),
    (M::BlockingUnreadInStatics, "gx-view::chars::attacked"),
];
