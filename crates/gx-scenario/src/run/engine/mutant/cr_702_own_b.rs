// group: Cr702OwnB + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_702_own_b`: a wrong engine of its own
//! for ids whose only kill the ledger credited to a neighbour (#4806; one id
//! per kill, #3507). Each variant turns on a `gx-view` point that breaks the
//! one rule and nothing else the scenario cites. Compiled in a debug build only.

group! {
    Cr702OwnB;
    /// A creature with two instances of fabricate lists only the first, so the
    /// second never triggers (CR 702.123b).
    FabricateSecondEnterLost,
    /// A creature with two instances of afterlife lists only the first, so the
    /// second never triggers (CR 702.135b).
    AfterlifeSecondDieDropped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FabricateSecondEnterLost, "second-enter-trigger-unlisted"),
    (M::AfterlifeSecondDieDropped, "second-die-trigger-unlisted"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FabricateSecondEnterLost,
        &["702.123b"],
        &["two-fabricate-instances-each-trigger-separately"],
    ),
    (
        M::AfterlifeSecondDieDropped,
        &["702.135b"],
        &["two-afterlife-instances-each-trigger-separately"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FabricateSecondEnterLost, "gx-view::trig_index"),
    (M::AfterlifeSecondDieDropped, "gx-view::trig_index"),
];
