// group: EngParty + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_party`: engine points for the size
//! of a party (CR 700.8a-c; `docs/rules/700-general.md`). A variant is a
//! one-line wrong branch in `gx-view` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngParty;
    /// The party is the number of creatures with a party type, four at most,
    /// not the roles they fill (CR 700.8a).
    PartyCountsCreatures,
    /// Each creature takes its first free party type in battlefield order and
    /// never gives it up, so a creature with two types can starve the next
    /// (CR 700.8b).
    PartyGreedyFirstType,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PartyCountsCreatures, "party-counts-creatures"),
    (M::PartyGreedyFirstType, "party-greedy-first-type"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PartyCountsCreatures,
        &["700.8a"],
        &["two-creatures-of-one-party-type-are-a-party-of-one"],
    ),
    (
        M::PartyGreedyFirstType,
        &["700.8b"],
        &["a-creature-with-two-party-types-fills-the-role-the-other-lacks"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PartyCountsCreatures, "gx-view::chars::party"),
    (M::PartyGreedyFirstType, "gx-view::chars::party"),
];
