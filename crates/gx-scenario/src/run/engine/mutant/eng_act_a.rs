//! `gx-scenario::run::engine::mutant::eng_act_a`: engine points for keyword
//! actions (CR 701.23e). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a
//! `HOMES` row and the `on(..)` call site.

group! {
    EngActA;
    /// A search shows every card it finds to all players although the effect
    /// has no instruction to reveal it (CR 701.23e).
    SearchRevealsFound,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::SearchRevealsFound, "search-reveals-found")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SearchRevealsFound,
    &["701.23e"],
    &["found-cards-are-not-revealed-unless-the-effect-says-so"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] =
    &[(M::SearchRevealsFound, "gx-core::control::choose::library::deliver_picks")];
