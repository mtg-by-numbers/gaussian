// group: EngRedirect + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_redirect`: the engine points for a
//! replacement that gives damage a new recipient (CR 614.9, 614.5). A variant
//! is a one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngRedirect;
    /// The redirect does nothing: the damage stays on its first recipient.
    RedirectDropped,
    /// The destination is not checked: a source that is no longer a creature,
    /// planeswalker or battle still receives the damage (CR 614.9).
    DepartedSourceStillHit,
    /// The redirect leaves the applied set, so it applies again to the same
    /// row (CR 614.5). Its scenario cites 614.9 only: it asks no choice, so the
    /// rule-wide `AppliedSetsDropped`, which clears the sets at a choice, cannot
    /// break it.
    RedirectAppliesTwice,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RedirectDropped, "redirect-dropped"),
    (M::DepartedSourceStillHit, "redirect-to-departed-lost"),
    (M::RedirectAppliesTwice, "redirect-applies-twice"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RedirectDropped,
        &["614.9"],
        &[
            "a-damage-to-a-player-is-dealt-to-the-redirecting-creature-instead",
            "a-real-aura-redirects-damage-to-you-to-the-enchanted-creature",
        ],
    ),
    (
        M::DepartedSourceStillHit,
        &["614.9"],
        &["a-damage-redirected-to-a-source-that-is-no-longer-a-creature-is-not-redirected"],
    ),
    (
        M::RedirectAppliesTwice,
        &["614.9"],
        &["two-redirects-that-point-at-each-other-apply-once-each"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RedirectDropped, "gx-core::replace::damage_to"),
    (M::DepartedSourceStillHit, "gx-core::replace::damage_to"),
    (M::RedirectAppliesTwice, "gx-core::replace"),
];
