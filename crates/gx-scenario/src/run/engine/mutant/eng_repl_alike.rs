// group: EngReplAlike + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_repl_alike`: the engine point for a
//! replacement order that is not asked because every candidate is one ability
//! over again (CR 616.1). The variant is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngReplAlike;
    /// No replacement order is asked: the first candidate applies, whatever
    /// the others do, whoever controls them and whatever they spend.
    ReplacementsNeverOrdered,
    /// A regeneration shield is a state of its own: two on one permanent are
    /// asked about like any other pair of shields (CR 616.1, 701.19a).
    RegenerationShieldsAlwaysAsked,
    /// Two effects that each prevent all of the damage are asked about, though
    /// the damage is gone whichever applies (CR 615.6, 616.1).
    PreventAllAlwaysAsked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReplacementsNeverOrdered, "replacements-never-ordered"),
    (
        M::RegenerationShieldsAlwaysAsked,
        "regeneration-shields-always-asked",
    ),
    (M::PreventAllAlwaysAsked, "prevent-all-always-asked"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ReplacementsNeverOrdered,
    &["616.1"],
    &[
        "two-damage-doublers-apply-in-order",
        "one-ability-beside-another-effect-is-still-a-choice",
        "one-ability-under-two-controllers-is-still-a-choice",
        "two-copies-of-an-effect-that-spends-its-source-are-a-choice",
        "a-real-land-with-two-of-the-same-aura-has-its-controller-choose-the-one-to-sacrifice",
        "a-real-land-with-two-of-the-same-aura-and-lethal-damage-has-its-controller-choose",
        "two-of-a-real-creature-that-exile-instead-of-a-draw-are-a-choice-for-each-draw",
    ],
),
(
    M::RegenerationShieldsAlwaysAsked,
    &["701.19a"],
    &["two-regeneration-shields-on-one-creature-are-not-a-choice"],
),
(
    M::PreventAllAlwaysAsked,
    &["615.6"],
    &["two-effects-that-prevent-all-of-the-damage-are-not-a-choice"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ReplacementsNeverOrdered, "gx-core::replace::alike"),
    (M::RegenerationShieldsAlwaysAsked, "gx-core::replace::alike"),
    (M::PreventAllAlwaysAsked, "gx-core::replace::alike"),
];
