//! `gx-scenario::run::engine::mutant::eng_shuffle`: the engine point for the
//! set members a shuffle carries (CR 701.24b, 701.24g, 401.4). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngShuffle;
    /// A shuffle drops every card of the library from the routine's set
    /// registers, so the card a search found, put on top after the shuffle,
    /// is no longer in its set and nothing moves (CR 701.24g, 401.4).
    ShuffleDropsSetMembers,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ShuffleDropsSetMembers, "shuffle-drops-set-members")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ShuffleDropsSetMembers,
    &["701.24b", "701.24g"],
    &["a-found-card-put-on-top-after-the-shuffle-is-on-top"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ShuffleDropsSetMembers, "gx-state::event::emit::sets")];
