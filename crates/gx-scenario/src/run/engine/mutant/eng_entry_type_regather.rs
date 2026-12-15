// group: EngEntryTypeRegather + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_entry_type_regather`: engine point for
//! the grants a creature type chosen as a permanent enters switches on
//! (CR 614.12; `docs/rules/614-replacement-effects.md`). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngEntryTypeRegather;
    /// Entry grants are gathered once, before the entering permanent's type is
    /// chosen, so a type it takes as it enters switches on no grant (CR 614.12).
    EntryTypeChoiceGathersOnce,
    /// A permanent that enters as a copy meets no entry grant, as if the grants were
    /// read only for the card that moves (CR 616.1c, 614.12).
    EntryCopyMeetsNoGrants,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::EntryTypeChoiceGathersOnce,
        "entry-type-choice-gathers-once",
    ),
    (M::EntryCopyMeetsNoGrants, "entry-copy-meets-no-grants"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EntryTypeChoiceGathersOnce,
        &["614.12"],
        &[
            "a-type-chosen-as-it-enters-counts-for-another-entry-replacement",
            "a-type-chosen-as-it-enters-raises-the-counters-the-permanent-enters-with",
            "two-permanents-entering-together-each-take-the-type-they-chose",
        ],
    ),
    (
        M::EntryCopyMeetsNoGrants,
        &["614.12"],
        &["a-clone-entering-as-a-chosen-type-creature-gets-the-grant"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::EntryTypeChoiceGathersOnce,
        "gx-core::act::entering::retype",
    ),
    (M::EntryCopyMeetsNoGrants, "gx-core::act::entering::copying"),
];
