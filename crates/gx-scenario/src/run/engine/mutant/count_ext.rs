// group: CountExt + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::count_ext`: the wrong layer walk for the
//! tests a count word's `ext` carries (CR 604.3a, 613.4c): the attachment test,
//! the host test and the colour test.

group! {
    CountExt;
    /// A count of objects "attached to it" ignores the attachment: every
    /// Aura on the battlefield counts, whatever it is attached to (CR 301.5,
    /// 303.4, 613.4c).
    CountAttachedIgnored,
    /// A count of permanents "of a colour" ignores the colour: every
    /// permanent counts (CR 105.2, 604.3a).
    CountColourIgnored,
    /// A count of "the counters on it" reads the object the source is
    /// attached to, not the source (CR 122.1, 604.3).
    CountersOnItReadHost,
    /// A count of objects "attached to a creature" ignores the host's types:
    /// an Aura on a land counts (CR 301.5, 303.4, 613.4c).
    CountHostTestIgnored,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CountAttachedIgnored, "count-attached-test-ignored"),
    (M::CountColourIgnored, "count-colour-test-ignored"),
    (M::CountersOnItReadHost, "count-counters-of-host"),
    (M::CountHostTestIgnored, "count-host-test-ignored"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountAttachedIgnored,
        &["613.4c"],
        &["a-real-pump-counts-the-auras-attached-to-it"],
    ),
    (
        M::CountColourIgnored,
        &["613.1e"],
        &["a-real-cda-counts-the-permanents-of-a-colour-you-control"],
    ),
    (
        M::CountersOnItReadHost,
        &["613.4c"],
        &["a-real-pump-counts-the-counters-on-its-source"],
    ),
    (
        M::CountHostTestIgnored,
        &["613.4c"],
        &["a-real-aura-pumps-by-the-auras-you-control-on-creatures"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CountAttachedIgnored, "gx-view::derive"),
    (M::CountColourIgnored, "gx-view::derive"),
    (M::CountersOnItReadHost, "gx-view::derive"),
    (M::CountHostTestIgnored, "gx-view::derive"),
];
