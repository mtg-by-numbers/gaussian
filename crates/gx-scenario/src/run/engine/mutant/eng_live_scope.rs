// group: EngLiveScope + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_live_scope`: engine points for live
//! rules-only continuous effects scoped to a resolving seat and/or excluding a
//! resolving object (CR 611.2c, 115.1, 400.7, 608.2d). Each variant toggles a
//! one-line wrong branch in `gx-view::chars::scope` behind
//! `gx_state::mutant::on("name")`; debug builds only.

group! {
    EngLiveScope;
    /// A live rules-only effect scoped to a target player ignores its recorded
    /// seat, affecting every seat's creatures instead (wrong, CR 611.2c, 115.1).
    LiveRuleIgnoresSeat,
    /// A live rules-only effect excluding a targeted or chosen creature ignores
    /// its recorded object, affecting that creature too (wrong, CR 611.2c, 400.7).
    LiveRuleIgnoresExclude,
}

const SEAT_ONLY: &str = "a-real-live-cant-block-reaches-only-the-target-players-creatures";
const EXCL_ONLY: &str = "a-real-live-cant-attack-spares-only-the-targeted-creature";
const BOTH: &str = "a-real-live-cant-block-spares-only-the-chosen-creature-of-target-opponent";

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LiveRuleIgnoresSeat, "live-rule-ignores-seat"),
    (M::LiveRuleIgnoresExclude, "live-rule-ignores-exclude"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::LiveRuleIgnoresSeat, &["611.1"], &[SEAT_ONLY, BOTH]),
    (M::LiveRuleIgnoresExclude, &["611.1"], &[EXCL_ONLY, BOTH]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LiveRuleIgnoresSeat, "gx-view::chars::scope"),
    (M::LiveRuleIgnoresExclude, "gx-view::chars::scope"),
];
