//! `gx-scenario::run::engine::mutant::cr_compile_frames_a`: wrong compiles of
//! the card frames (CR 716.1, 716.2) and of union-batch single-object arms
//! (CR 601.2c, 608.2b). A variant is a one-line wrong branch in
//! `gx-compile` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it).

group! {
    CrCompileFramesA;
    /// The compile gives an Adventure's inset row the creature's card types, so
    /// the Adventure is a creature spell, not an instant or sorcery
    /// (CR 716.1, 716.2).
    AdventureInsetTakesMainTypes,
    /// The compile moves only the first of the cards a spell names in the
    /// graveyard ("return target creature card and target land card"), so the
    /// second named card stays where it was (CR 601.2c).
    NamedGraveyardFirstOnly,
    /// A union-batch single-object or single-seat arm deduplicates against earlier arms with
    /// `JUMP_IF_NOT` + `JUMP` instead of `JUMP_IF`, so an illegal earlier
    /// target's dead comparison register skips remaining legal targets
    /// (CR 608.2b).
    UnionBatchDeadPrevSkips,
    /// A set that leaves out a target leaves out every object when that target was not chosen
    /// (CR 601.2c, 608.2c).
    UnchosenTargetLeavesAllOut,
    /// The separate acts of one instruction ("a counter on this and a counter
    /// on that") compile as one union, so an object both name gets only the
    /// first counter (CR 608.2f, 122.1a).
    SeparateActsAreOneUnion,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AdventureInsetTakesMainTypes,
        &["716.1", "716.2"],
        &["an-adventurer-inset-is-an-instant-or-sorcery-with-its-own-cost"],
    ),
    (
        M::NamedGraveyardFirstOnly,
        &["601.2c"],
        &["two-named-graveyard-cards-return-in-one-resolution"],
    ),
    (
        M::UnionBatchDeadPrevSkips,
        &["608.2b"],
        &["a-multi-target-union-batch-acts-on-remaining-legal-target"],
    ),
    (
        M::UnchosenTargetLeavesAllOut,
        &["601.2c"],
        &["a-sweep-of-all-others-takes-everyone-when-no-target-was-chosen"],
    ),
    (
        M::SeparateActsAreOneUnion,
        &["122.1a"],
        &["two-placements-on-one-permanent-are-both-put"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AdventureInsetTakesMainTypes, "gx-compile::layout"),
    (M::NamedGraveyardFirstOnly, "gx-compile::routine::members"),
    (M::UnionBatchDeadPrevSkips, "gx-compile::routine::guards"),
    (M::UnchosenTargetLeavesAllOut, "gx-compile::routine::guards"),
    (
        M::SeparateActsAreOneUnion,
        "gx-compile::routine::flow::union",
    ),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AdventureInsetTakesMainTypes => "adventure-inset-takes-main-types",
        M::NamedGraveyardFirstOnly => "named-graveyard-first-only",
        M::UnionBatchDeadPrevSkips => "union-batch-dead-prev-skips",
        M::UnchosenTargetLeavesAllOut => "unchosen-target-leaves-all-out",
        M::SeparateActsAreOneUnion => "separate-acts-are-one-union",
    }
}
