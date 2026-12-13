// group: RulesSortB + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_sort_b`: engine points for the
//! ids of CR 707 proved on made-up cards (#4859, batch 2). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    RulesSortB;
    /// A copy effect's added keyword is lost once a second object holds the
    /// same copy patch: a copy of the copy lacks what the first gained
    /// (wrong, CR 707.9a).
    CopyKeywordLostOnRecopy,
    /// The copy of an ability names no source: what it does reads nothing of
    /// the object the original came from (wrong, CR 707.10b).
    CopiedAbilitySourceDropped,
    /// An anchored ability on a token copy reads no word, so it works
    /// whatever the copy chose: the link to the choice is gone on the copy
    /// (wrong, CR 707.7).
    CopyAnchoredAbilityUnlinked,
    /// A copy exception that sets the size leaves the copied ability that
    /// defines it, which then overrides the set value (wrong, CR 707.9d).
    CopyExceptionKeepsSizeAbility,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CopyKeywordLostOnRecopy, "copy-exception-keyword-lost-on-recopy"),
    (M::CopiedAbilitySourceDropped, "copied-ability-source-dropped"),
    (M::CopyAnchoredAbilityUnlinked, "copy-anchored-ability-unlinked"),
    (M::CopyExceptionKeepsSizeAbility, "copy-exception-keeps-defining-ability"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CopyKeywordLostOnRecopy,
        &["707.9a"],
        &["a-keyword-a-copy-gained-is-copied-again"],
    ),
    (
        M::CopiedAbilitySourceDropped,
        &["707.10b"],
        &["a-copy-of-an-ability-has-the-same-source"],
    ),
    (
        M::CopyAnchoredAbilityUnlinked,
        &["707.7"],
        &["a-copy-of-a-linked-ability-stays-linked-on-the-copy"],
    ),
    (
        M::CopyExceptionKeepsSizeAbility,
        &["707.9d"],
        &["a-copy-with-a-set-size-drops-the-ability-that-set-the-size"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopyKeywordLostOnRecopy, "gx-view::chars"),
    (M::CopiedAbilitySourceDropped, "gx-state::event"),
    (M::CopyAnchoredAbilityUnlinked, "gx-core::trigger"),
    (M::CopyExceptionKeepsSizeAbility, "gx-view::ce"),
];
