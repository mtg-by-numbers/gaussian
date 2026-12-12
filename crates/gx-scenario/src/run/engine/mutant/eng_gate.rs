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
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::GateFilterIgnored, "static-gate-filter-ignored"),
    (M::HostFilterIgnored, "static-host-filter-ignored"),
    (M::SourceNotTested, "static-source-filter-ignored"),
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
        ],
    ),
    (
        M::HostFilterIgnored,
        &["611.3a"],
        &["a-static-gated-on-its-hosts-colour"],
    ),
    (
        M::SourceNotTested,
        &["611.3a", "722.2a"],
        &[
            "a-static-gated-on-its-own-counters",
            "a-station-band-applies-at-its-charge-count",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GateFilterIgnored, "gx-view::chars::scope"),
    (M::HostFilterIgnored, "gx-view::chars::scope"),
    (M::SourceNotTested, "gx-view::chars::scope"),
];
