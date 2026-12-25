// group: EngSharesName + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_shares_name`: the engine point of a
//! filter that keeps the objects with the name, a colour or a card type of an earlier
//! target (CR 201.2a, 105.2, 205.2a, 115.3). A variant is a one-line wrong branch
//! in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngSharesName;
    /// The context holds no name for any earlier target, so a name filter
    /// matches no other object (wrong, CR 201.2a).
    SharesNameUnread,
    /// The context holds no colours or card types for any earlier target, so a
    /// filter for "shares a colour / a card type with" matches no object (wrong,
    /// CR 105.2, 205.2a).
    SharesSigUnread,
    /// A target the resolving object has moved has no name, colours or card types, not
    /// the ones it had as it left, so nothing shares one with it (wrong, CR 608.2h).
    DepartedTargetUnread,
    /// The filter's host is the ability's source itself, which is gone once it was
    /// sacrificed, so no creature takes "enchanted creature or one that shares a
    /// type with it" (wrong, CR 608.2h, 303.4).
    HostRefNamesSource,
    /// The host's creature types are not read, so only the host itself is taken
    /// (wrong, CR 205.3m).
    HostTypesUnread,
    /// A host that has left the battlefield has no creature types, not the ones it had as
    /// it left, so nothing shares one with it (wrong, CR 608.2h).
    DepartedHostUnread,
    /// An object with every creature type carries none to share (wrong, CR 702.73a).
    ChangelingTypesUnread,
    /// The creature types of the object a trigger's event is about are not read, so
    /// a candidate shares none with it (wrong, CR 205.3m, 603.2).
    EventTypesUnread,
    /// An event subject that has left the battlefield has no creature types, not the ones
    /// it had as it left (wrong, CR 603.10a, 608.2h).
    EventHeldUnread,
    /// The creature types of the ability's source are not read, so a candidate shares
    /// none with it (wrong, CR 205.3m).
    SourceTypesUnread,
    /// A source that has left the battlefield has no creature types, not the ones it
    /// had as it left (wrong, CR 205.3m, 608.2h).
    SourceHeldUnread,
    /// The colours of the permanents are not read, so no colour is the most common
    /// (wrong, CR 105.1, 105.2).
    CommonColourUnread,
    /// Of colours tied for most common only the first counts (wrong, CR 105.1: "or a
    /// color tied for most common").
    CommonColourTieFirst,
    /// "A creature you control" counts the creatures of every seat (wrong, CR 109.4).
    CommonColourAnyController,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SharesNameUnread, "shares-name-unread"),
    (M::SharesSigUnread, "shares-sig-unread"),
    (M::DepartedTargetUnread, "departed-target-shares-nothing"),
    (M::HostRefNamesSource, "host-ref-names-source"),
    (M::HostTypesUnread, "host-types-unread"),
    (M::DepartedHostUnread, "departed-host-types-unread"),
    (M::ChangelingTypesUnread, "changeling-types-unread"),
    (M::EventTypesUnread, "event-ref-types-unread"),
    (M::EventHeldUnread, "event-ref-held-unread"),
    (M::SourceTypesUnread, "source-ref-types-unread"),
    (M::SourceHeldUnread, "source-ref-held-unread"),
    (M::CommonColourUnread, "common-colour-unread"),
    (M::CommonColourTieFirst, "common-colour-tie-first"),
    (M::CommonColourAnyController, "common-colour-any-controller"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SharesNameUnread,
        &["609.1"],
        &["a-real-destroy-with-the-same-name-takes-every-copy-of-the-target"],
    ),
    (
        M::SharesSigUnread,
        &["105.2"],
        &["a-real-destroy-takes-each-enchantment-that-shares-a-colour-with-the-target"],
    ),
    (
        M::DepartedTargetUnread,
        &["608.2h"],
        &[
            "a-real-counterspell-lets-a-spell-that-shares-a-type-with-the-countered-one-be-cast",
            "a-real-bottomed-permanent-is-compared-by-the-types-it-had",
        ],
    ),
    (
        M::HostRefNamesSource,
        &["205.3m", "608.2h"],
        &["a-real-sacrificed-aura-pumps-each-creature-sharing-a-type-with-its-host"],
    ),
    (
        M::HostTypesUnread,
        &["205.3m", "608.2h"],
        &["a-real-sacrificed-aura-pumps-each-creature-sharing-a-type-with-its-host"],
    ),
    (
        M::DepartedHostUnread,
        &["608.2h"],
        &[
            "a-real-sacrificed-aura-pumps-by-the-types-of-a-host-that-was-destroyed",
            "a-real-sacrificed-aura-pumps-by-the-types-of-a-host-returned-to-hand",
            "a-real-upkeep-trigger-of-an-aura-reads-the-types-of-a-host-that-died",
        ],
    ),
    (
        M::ChangelingTypesUnread,
        &["205.3m", "608.2h"],
        &["a-real-sacrificed-aura-pumps-each-creature-sharing-a-type-with-its-host"],
    ),
    (
        M::EventTypesUnread,
        &["205.3m"],
        &["a-real-attack-trigger-pumps-per-attacker-sharing-a-type"],
    ),
    (
        M::EventHeldUnread,
        &["205.3m"],
        &["a-real-dying-creature-reveals-a-card-sharing-its-type"],
    ),
    (
        M::SourceTypesUnread,
        &["205.3m"],
        &["a-real-attack-trigger-counts-creatures-sharing-a-type-with-its-source"],
    ),
    (
        M::SourceHeldUnread,
        &["205.3m", "608.2h"],
        &["a-real-attack-trigger-counts-creatures-sharing-a-type-with-its-source-as-it-left"],
    ),
    (
        M::CommonColourUnread,
        &["105.2"],
        &[
            "a-real-bounce-spell-takes-a-permanent-of-the-most-common-colour",
            "a-real-cast-trigger-passes-over-a-spell-that-shares-a-colour",
        ],
    ),
    (
        M::CommonColourTieFirst,
        &["105.1"],
        &["a-real-bounce-spell-takes-a-permanent-of-a-colour-tied-for-most-common"],
    ),
    (
        M::CommonColourAnyController,
        &["105.2"],
        &["a-real-counterspell-ignores-a-creature-of-another-seat-or-another-colour"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SharesNameUnread, "gx-core::filter_cx::targets::fill_names"),
    (M::SharesSigUnread, "gx-core::filter_cx::targets::fill_names"),
    (M::DepartedTargetUnread, "gx-core::filter_cx::targets::fill_names"),
    (M::HostRefNamesSource, "gx-core::filter_cx::host::fill"),
    (M::HostTypesUnread, "gx-core::filter_cx::host::fill"),
    (M::DepartedHostUnread, "gx-core::filter_cx::host::fill"),
    (M::ChangelingTypesUnread, "gx-view::chars::subtype::creature_types_of"),
    (M::EventTypesUnread, "gx-core::filter_cx::event_ref::fill"),
    (M::EventHeldUnread, "gx-core::filter_cx::event_ref::fill"),
    (M::SourceTypesUnread, "gx-core::filter_cx::source_ref::fill"),
    (M::SourceHeldUnread, "gx-core::filter_cx::source_ref::fill"),
    (M::CommonColourUnread, "gx-core::filter_cx::common_colour::fill"),
    (M::CommonColourTieFirst, "gx-core::filter_cx::common_colour::fill"),
    (M::CommonColourAnyController, "gx-core::filter_cx::common_colour::fill"),
];
