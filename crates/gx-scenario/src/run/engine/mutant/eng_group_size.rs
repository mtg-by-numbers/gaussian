// group: EngGroupSize + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_group_size`: engine points for the size of a trigger's group of objects
//! (`gx-core::trigger::group`, `gx-core::trigger::held`, `gx-state`'s targets pool; CR 508.3d, 603.2c, 603.7c). A variant is a one-line wrong branch in
//! `gx-core` or `gx-state` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngGroupSize;
    /// A group of more than 32 objects keeps the first 32 (wrong, CR 603.2c, 603.7c).
    GroupKeepsThirtyTwo,
    /// The run of a group of more than 32 starts at an entry that its word cannot name, so the
    /// ability is about other entries (wrong, CR 603.2c).
    LongRunStartsAnywhere,
    /// Of the triggers that wait on the stack only the first keeps what a member that leaves last
    /// looked like (wrong, CR 603.2c, 608.2h).
    LeavingMemberToldToOneTrigger,
    /// An ability about one object, which its `choice_at` names in place of a run, has lost that
    /// object (wrong, CR 608.2h, 700.2b, 707.10, 800.4a).
    LoneEventObjectUnread,
    /// Of more than 64 objects that leave together nothing is known to the abilities about them
    /// (wrong, CR 608.2h).
    WideDepartureForgetsTheRest,
    /// Of the sources that leave or phase out together only the first 24 are known to the abilities that wait
    /// (wrong, CR 113.7a, 608.2h).
    WideDepartureForgetsASource,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::GroupKeepsThirtyTwo, "group-keeps-thirty-two"),
    (M::LongRunStartsAnywhere, "long-run-starts-anywhere"),
    (
        M::LeavingMemberToldToOneTrigger,
        "leaving-member-told-to-one-trigger",
    ),
    (M::LoneEventObjectUnread, "lone-event-object-unread"),
    (
        M::WideDepartureForgetsTheRest,
        "wide-departure-forgets-the-rest",
    ),
    (M::WideDepartureForgetsASource, "wide-departure-forgets-a-source"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GroupKeepsThirtyTwo,
        &["508.3d", "603.2c", "603.7c"],
        &[
            "each-of-thirty-three-creatures-that-die-together-is-in-the-group-of-their-deaths",
            "each-of-thirty-three-attackers-is-in-the-group-of-their-attack",
            "each-of-thirty-three-tokens-made-by-one-attack-is-sacrificed-at-the-end-step",
        ],
    ),
    (
        M::LongRunStartsAnywhere,
        &["603.2c"],
        &["two-watchers-of-thirty-three-entering-creatures-each-give-every-one-a-counter"],
    ),
    (
        M::LeavingMemberToldToOneTrigger,
        &["603.2c", "608.2h"],
        &[
            "two-watchers-of-thirty-three-creatures-that-leave-while-both-wait-are-each-about-all-of-them",
        ],
    ),
    (
        M::LoneEventObjectUnread,
        &["400.7", "603.3", "608.2h", "700.2b", "707.10", "800.4"],
        &[
            "a-later-chapter-with-a-target-returns-it-aa913409",
            "a-copy-of-a-trigger-is-about-the-same-entering-creature",
            "a-hundred-seventy-triggers-on-the-stack-are-each-about-their-own-creature",
            "a-modal-trigger-about-an-entering-land-untaps-that-land",
            "a-trigger-about-an-attacking-creature-costs-the-player-who-took-it",
            "a-trigger-about-an-attacking-creature-that-left-costs-the-last-player-who-controlled-it",
            "a-trigger-about-an-entering-creature-does-not-follow-it-out-and-back",
            "a-trigger-of-a-player-who-stays-keeps-its-creature-when-another-watcher-leaves",
        ],
    ),
    (
        M::WideDepartureForgetsTheRest,
        &["608.2h"],
        &[
            "sixty-five-creatures-that-leave-at-once-are-each-known-to-their-ability",
            "sixty-five-creatures-that-leave-at-once-are-each-known-to-two-abilities",
        ],
    ),
    (
        M::WideDepartureForgetsASource,
        &["608.2h"],
        &[
            "twenty-five-sources-that-die-as-their-triggers-wait-each-deal-with-lifelink",
            "twenty-five-sources-that-die-at-once-are-each-known-to-their-ability",
            "twenty-five-sources-that-phase-out-at-once-are-each-known-to-their-ability",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GroupKeepsThirtyTwo, "gx-core::trigger::group"),
    (M::LongRunStartsAnywhere, "gx-state::event::emit::cast"),
    (M::LeavingMemberToldToOneTrigger, "gx-core::act::lki"),
    (
        M::LoneEventObjectUnread,
        "gx-state::event::emit::triggers::group",
    ),
    (M::WideDepartureForgetsTheRest, "gx-core::act::lki::group"),
    (M::WideDepartureForgetsASource, "gx-core::act::lki::rest"),
];
