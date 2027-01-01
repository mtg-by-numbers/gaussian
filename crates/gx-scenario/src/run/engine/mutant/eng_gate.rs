//! `gx-scenario::run::engine::mutant::eng_gate`: the engine point for a static
//! gated on controlling a permanent that passes a whole filter, "as long as
//! you control a [filter]" (CR 611.3a, 109.4; sb-run15). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngGate;
    /// The layer walk counts the gate by its type mask alone and drops its
    /// filter, so any permanent of its controller, the source included,
    /// turns the static on (CR 611.3a).
    GateFilterIgnored,
    /// A static gated on the object its source is attached to, "as long as
    /// enchanted creature is red", does not test that object: any host turns
    /// the static on (CR 611.3a, 303.4).
    HostFilterIgnored,
    /// A static gated on its own source, "as long as this has four or more
    /// counters", does not test the source: it always applies (CR 611.3a,
    /// 122.1).
    SourceNotTested,
    /// A gate on what any player or an opponent controls counts only the
    /// permanents of the static's own controller, as the "you" form does
    /// (CR 611.3a, 109.4, 102.1).
    GateCountsOnlyYours,
    /// A gate on what any player controls counts only the permanents of the
    /// static's opponents, so its own controller's black permanent is not
    /// counted (CR 611.3a, 109.4).
    GateCountsOnlyOpponents,
    /// A source or host test that reads a this-turn history flag is not decided
    /// again when the flag moves, so it keeps the answer of the last walk
    /// (CR 611.3a, 120.3).
    HistoryNotRewalked,
    /// A gate that reads the status of the permanents it counts, or of its host
    /// (tapped, attacking, blocking), is not decided again when a status alone
    /// moves, so it keeps the answer of the last walk (CR 611.3a, 110.5, 506.4).
    StatusNotRewalked,
    /// A count gate that reads the power or toughness of the permanents it
    /// counts (a rules-layer part's, final after layer 7) is not decided again
    /// when a power moves, so it keeps the answer of the last walk (CR 611.3a,
    /// 613.4, 613.11).
    PowerNotRewalked,
    /// A static whose scope names its own source's name, "creatures named
    /// this", never learns that name in the layer walk, so it reaches no
    /// creature (CR 201.5, 604.2, 611.3a).
    SourceNameUnread,
    /// The permanents a gate counts, its host and its source are asked for the name, the size and the
    /// keywords of their cards, as if no effect had changed them (CR 611.3a, 613.1).
    AsksThePrintedCard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::GateFilterIgnored, "static-gate-filter-ignored"),
    (M::HostFilterIgnored, "static-host-filter-ignored"),
    (M::SourceNotTested, "static-source-filter-ignored"),
    (M::GateCountsOnlyYours, "static-gate-counts-only-yours"),
    (M::GateCountsOnlyOpponents, "static-gate-counts-only-opponents"),
    (M::HistoryNotRewalked, "static-gate-history-not-rewalked"),
    (M::StatusNotRewalked, "static-gate-status-not-rewalked"),
    (M::PowerNotRewalked, "static-gate-power-not-rewalked"),
    (M::SourceNameUnread, "static-source-name-unread"),
    (M::AsksThePrintedCard, "static-gate-asks-the-printed-card"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GateFilterIgnored,
        &["611.3a"],
        &[
            "a-real-static-gated-on-another-permanent-of-a-subtype",
            "a-real-static-gated-on-another-permanent-of-a-colour",
            "a-static-gated-on-controlling-no-untapped-land",
            "a-real-creature-must-attack-until-its-controller-has-the-one-with-the-name",
            "a-real-creature-grows-once-for-either-of-two-names",
            "a-real-pair-of-equipment-is-stronger-while-both-are-worn",
            "a-real-equipment-asks-its-own-controller-for-the-creature-that-wears-the-other",
            "a-real-vehicle-is-a-creature-with-eight-of-its-name",
            "a-real-bonus-asks-what-its-own-source-chose-and-nothing-when-it-chose-nothing",
        ],
    ),
    (
        M::HostFilterIgnored,
        &["611.3a"],
        &[
            "a-static-gated-on-its-hosts-colour",
            "a-creature-with-counters-of-a-real-aura-stays-tapped-until-they-are-gone",
            "a-real-aura-turns-damage-to-toughness-only-with-vigilance",
            "a-real-aura-protects-its-creature-only-while-it-is-untapped",
        ],
    ),
    (
        M::SourceNotTested,
        &["611.3a", "722.2a"],
        &[
            "a-static-gated-on-its-own-counters",
            "a-real-creature-attacks-and-blocks-only-at-power-six",
            "a-real-defender-attacks-at-power-five-of-its-own",
            "a-static-gated-on-its-source-being-dealt-damage-this-turn",
            "a-station-band-applies-at-its-charge-count",
        ],
    ),
    (
        M::GateCountsOnlyYours,
        &["611.3a"],
        &[
            "a-static-on-any-players-permanent-counts-another-players",
            "a-static-on-an-opponents-permanent-counts-no-one-else",
        ],
    ),
    (
        M::GateCountsOnlyOpponents,
        &["611.3a"],
        &["a-static-on-any-players-permanent-counts-your-own"],
    ),
    (
        M::HistoryNotRewalked,
        &["611.3a"],
        &["a-static-gated-on-its-source-being-dealt-damage-this-turn"],
    ),
    (
        M::StatusNotRewalked,
        &["611.3a"],
        &[
            "a-static-gated-on-controlling-no-untapped-land",
            "a-real-aura-asks-whether-its-creature-is-attacking",
            "a-real-aura-protects-its-creature-only-while-it-is-untapped",
        ],
    ),
    (
        M::PowerNotRewalked,
        &["611.3a"],
        &["a-real-defender-attacks-once-a-creature-has-power-four"],
    ),
    (
        M::SourceNameUnread,
        &["611.3a"],
        &["a-static-over-its-sources-own-name-reaches-each-namesake"],
    ),
    (
        M::AsksThePrintedCard,
        &["611.3a"],
        &[
            "a-real-creature-attacks-and-blocks-only-at-power-six",
            "a-real-creature-that-attacked-at-power-six-goes-on-attacking-with-less",
            "a-real-defender-attacks-at-power-five-of-its-own",
            "a-real-aura-turns-damage-to-toughness-only-with-vigilance",
            "a-real-creature-must-attack-until-its-controller-has-the-one-with-the-name",
            "a-real-vehicle-is-a-creature-with-eight-of-its-name",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GateFilterIgnored, "gx-view::chars::scope"),
    (M::HostFilterIgnored, "gx-view::chars::scope"),
    (M::SourceNotTested, "gx-view::chars::scope"),
    (M::GateCountsOnlyYours, "gx-view::chars::scope"),
    (M::GateCountsOnlyOpponents, "gx-view::chars::scope"),
    (M::HistoryNotRewalked, "gx-view::ce::quiet"),
    (M::StatusNotRewalked, "gx-view::ce::statics"),
    (M::PowerNotRewalked, "gx-view::ce::statics"),
    (M::SourceNameUnread, "gx-view::chars::scope"),
    (M::AsksThePrintedCard, "gx-view::chars::scope"),
];
