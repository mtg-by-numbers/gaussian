//! `gx-scenario::run::engine::mutant::eng_renown`: engine points for renown
//! (CR 702.112, 603.4; `docs/rules/702-b-triggers.md`). A variant is a one-line
//! wrong branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngRenown;
    /// `DESIGNATE obj, OBJ_RENOWNED` writes nothing, so a creature that
    /// triggers renown never becomes renowned (CR 702.112a, 702.112b).
    RenownedNotDesignated,
    /// The trigger's "if it isn't renowned" reads the designation as unset when
    /// the event occurs, so a renowned creature triggers again (CR 603.4).
    RenownCondIgnored,
    /// The re-test of "if it isn't renowned" as the trigger resolves reads the
    /// designation as unset, so the second instance does its work (CR 608.2a,
    /// 702.112c).
    RenownRecheckUnseen,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RenownedNotDesignated, "renowned-not-designated"),
    (M::RenownCondIgnored, "renown-cond-ignored"),
    (M::RenownRecheckUnseen, "renown-recheck-unseen"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RenownedNotDesignated,
        &["702.112", "702.112b"],
        &[
            "a-creature-with-renown-gets-counters-and-becomes-renowned",
            "renowned-lasts-only-while-the-permanent-stays",
        ],
    ),
    (
        M::RenownCondIgnored,
        &["702.112a", "603.4"],
        &["a-double-striker-with-renown-is-renowned-after-the-first-hit"],
    ),
    (
        M::RenownRecheckUnseen,
        &["702.112c", "608.2a"],
        &["two-renown-instances-put-counters-once"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RenownedNotDesignated, "gx-core::exec::status::flag_designation"),
    (M::RenownCondIgnored, "gx-core::trigger::cond"),
    (M::RenownRecheckUnseen, "gx-core::facts::renowned"),
];
