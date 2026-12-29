// group: PlotFromTop + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::plot_from_top`: wrong engines of plotting the top card of a library
//! (CR 116.2k, 702.170a).

group! {
    PlotFromTop;
    /// Only a card with plot of its own is plotted from the library (wrong, CR 702.170a).
    GivenCostUnread,
    /// A card with plot is plotted from the library for the cost given alone (wrong, CR 702.170a).
    OwnPlotLost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::GivenCostUnread, "top-card-has-no-plot"),
    (M::OwnPlotLost, "top-card-own-plot-lost"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GivenCostUnread,
        &["702.170a"],
        &["a-real-creature-plots-the-top-card-of-the-library-for-its-mana-cost"],
    ),
    (
        M::OwnPlotLost,
        &["702.170a"],
        &["a-real-card-with-plot-on-the-library-is-plotted-for-either-cost"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GivenCostUnread, "gx-core::control::special::plot"),
    (M::OwnPlotLost, "gx-core::control::special::plot"),
];
