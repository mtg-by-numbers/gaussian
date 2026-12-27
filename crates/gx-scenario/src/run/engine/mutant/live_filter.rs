// group: LiveFilter + HOMES + SCOPED + POINTS
//! Engine points: which objects a resolved effect reaches (CR 611.2c), each a one-line wrong
//! branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    LiveFilter;
    /// A rules-only effect reaches the creatures its words leave out (CR 611.2c).
    LiveFilterUnread,
    /// "You" of a resolved effect is whoever controls its source now (CR 109.5).
    LiveYouIsSourceController,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LiveFilterUnread, "live-effect-filter-unread"),
    (M::LiveYouIsSourceController, "live-effect-follows-its-source"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LiveFilterUnread,
        &["611.1", "510.1a"],
        &[
            "a-real-live-cant-block-of-a-keyword-reads-each-creature-as-it-is",
            "a-real-live-cant-block-of-a-power-reads-each-creature-as-it-is",
            "a-real-live-cant-block-reaches-a-creature-that-phases-in-later",
            "a-real-live-cant-block-of-a-colour-spares-a-face-down-creature",
            "a-real-toughness-for-damage-effect-skips-a-creature-of-greater-power",
            "a-real-live-cant-block-goes-on-after-its-controller-left-the-game",
        ],
    ),
    (
        M::LiveYouIsSourceController,
        &["611.1"],
        &["a-real-live-permission-stays-its-activators-when-the-source-changes-hands"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LiveFilterUnread, "gx-view::ce"),
    (M::LiveYouIsSourceController, "gx-view::chars"),
];
