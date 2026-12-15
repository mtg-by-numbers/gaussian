// group: CrKeywords3 + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_keywords_3`: a wrong engine of its own
//! for the keywords built in #4858's third batch (storm, casualty). Each is a wrong
//! lowering behind `toggle::on("name")` ([`toggle`] names it); debug builds only.

group! {
    CrKeywords3;
    /// Storm counts the spell itself among the spells cast before it (wrong,
    /// CR 702.40a).
    StormCountsItself,
    /// Storm counts only the controller's own spells (wrong, CR 702.40a).
    StormCountsOwnSpells,
    /// Storm reads the tally as its trigger resolves (wrong, CR 702.40a).
    StormReadsTallyAtResolution,
    /// Casualty takes a creature of any power for its cost (wrong, CR
    /// 702.153a).
    CasualtyAnyCreature,
    /// Casualty pays its cost but copies nothing (wrong, CR 702.153a).
    CasualtyNeverCopies,
    /// Replicate copies the spell once however often its cost was paid (wrong,
    /// CR 702.56a).
    ReplicateCopiesOnce,
    /// Replicate pays its cost but copies nothing (wrong, CR 702.56a).
    ReplicateNeverCopies,
    /// Conspire taps creatures of any colour (wrong, CR 702.78a).
    ConspireAnyColour,
    /// Conspire taps its creatures but copies nothing (wrong, CR 702.78a).
    ConspireNeverCopies,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::StormCountsItself => Some("storm-counts-itself"),
        M::StormCountsOwnSpells => Some("storm-counts-own-spells"),
        M::StormReadsTallyAtResolution => Some("storm-reads-tally-at-resolution"),
        M::CasualtyAnyCreature => Some("casualty-any-creature"),
        M::CasualtyNeverCopies => Some("casualty-never-copies"),
        M::ReplicateCopiesOnce => Some("replicate-copies-once"),
        M::ReplicateNeverCopies => Some("replicate-never-copies"),
        M::ConspireAnyColour => Some("conspire-any-colour"),
        M::ConspireNeverCopies => Some("conspire-never-copies"),
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::StormCountsItself,
        &["702.40a"],
        &["a-real-storm-spell-copies-once-per-spell-cast-before-it-by-any-player"],
    ),
    (
        M::StormReadsTallyAtResolution,
        &["702.40a"],
        &["a-real-storm-spell-copies-once-per-spell-cast-before-it-by-any-player"],
    ),
    (
        M::StormCountsOwnSpells,
        &["702.40a"],
        &["a-real-storm-spell-copies-once-per-spell-cast-before-it-by-any-player"],
    ),
    (
        M::CasualtyAnyCreature,
        &["702.153a"],
        &["a-real-casualty-spell-sacrificing-a-big-enough-creature-is-copied"],
    ),
    (
        M::CasualtyNeverCopies,
        &["702.153a"],
        &["a-real-casualty-spell-sacrificing-a-big-enough-creature-is-copied"],
    ),
    (
        M::ReplicateCopiesOnce,
        &["702.56a"],
        &["a-real-replicate-spell-paid-twice-is-copied-twice"],
    ),
    (
        M::ReplicateNeverCopies,
        &["702.56a"],
        &["a-real-replicate-spell-paid-twice-is-copied-twice"],
    ),
    (
        M::ConspireAnyColour,
        &["702.78a"],
        &["a-real-conspire-spell-taps-two-creatures-of-its-colour-and-is-copied"],
    ),
    (
        M::ConspireNeverCopies,
        &["702.78a"],
        &["a-real-conspire-spell-taps-two-creatures-of-its-colour-and-is-copied"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::StormCountsItself, "gx-front::lower::mech::kw3::trig"),
    (M::StormCountsOwnSpells, "gx-front::lower::mech::kw3::trig"),
    (M::StormReadsTallyAtResolution, "gx-front::lower::mech::kw3::trig"),
    (M::CasualtyAnyCreature, "gx-front::lower::mech::kw3::casualty"),
    (M::CasualtyNeverCopies, "gx-front::lower::mech::kw3::casualty"),
    (M::ReplicateCopiesOnce, "gx-front::lower::mech::kw3::replicate"),
    (M::ReplicateNeverCopies, "gx-front::lower::mech::kw3::replicate"),
    (M::ConspireAnyColour, "gx-front::lower::mech::kw3::conspire"),
    (M::ConspireNeverCopies, "gx-front::lower::mech::kw3::conspire"),
];
