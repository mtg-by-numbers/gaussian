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
    /// `LoadedRunsLoseAppliedSets` point, which empties the sets of the runs a
    /// choice suspended, cannot break it.
    RedirectAppliesTwice,
    /// A shield that redirects "to you" reads "you" as the controller of the
    /// object the shield protects, not of the effect that made it (CR 614.9).
    RedirectToRecipientsController,
    /// A "the next N" redirect sends the whole row to the new recipient while
    /// the covered part is also redirected, so the rest is dealt twice (CR 615.7, 614.9).
    RedirectNextTakesWholeRow,
    /// A chosen-source redirect shield redirects the damage of every source
    /// (CR 615.6, 614.9).
    RedirectChosenSourceIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RedirectDropped, "redirect-dropped"),
    (M::DepartedSourceStillHit, "redirect-to-departed-lost"),
    (M::RedirectAppliesTwice, "redirect-applies-twice"),
    (M::RedirectToRecipientsController, "redirect-to-recipients-controller"),
    (M::RedirectNextTakesWholeRow, "redirect-next-n-whole"),
    (M::RedirectChosenSourceIgnored, "redirect-source-any"),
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
            "a-real-aura-sends-its-creatures-damage-to-the-player-who-controls-it",
            "a-real-creature-does-not-take-what-the-chosen-source-deals-to-another-creature",
            "a-real-samurai-takes-what-a-chosen-source-deals-to-another-creature-less-its-shield",
        ],
    ),
    (
        M::DepartedSourceStillHit,
        &["614.9"],
        &[
            "a-damage-redirected-to-a-source-that-is-no-longer-a-creature-is-not-redirected",
            "a-real-samurai-that-left-takes-no-damage-of-the-chosen-source",
        ],
    ),
    (
        M::RedirectAppliesTwice,
        &["614.9"],
        &["two-redirects-that-point-at-each-other-apply-once-each"],
    ),
    (
        M::RedirectToRecipientsController,
        &["614.9"],
        &["a-real-all-damage-redirect-this-turn-goes-to-its-caster"],
    ),
    (
        M::RedirectNextTakesWholeRow,
        &["614.9"],
        &["a-real-next-one-redirect-leaves-the-rest-of-the-damage-where-it-was"],
    ),
    (
        M::RedirectChosenSourceIgnored,
        &["614.9"],
        &[
            "a-real-chosen-source-redirect-sends-only-that-sources-next-damage-to-you",
            "a-real-creature-takes-the-damage-of-the-one-chosen-spell-of-two-alike",
            "a-real-creature-takes-the-next-damage-of-a-chosen-permanent-once",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RedirectDropped, "gx-core::replace::damage_to"),
    (M::DepartedSourceStillHit, "gx-core::replace::damage_to"),
    (M::RedirectAppliesTwice, "gx-core::replace"),
    (M::RedirectToRecipientsController, "gx-core::replace::damage_to"),
    (M::RedirectNextTakesWholeRow, "gx-core::replace::damage_to"),
    (M::RedirectChosenSourceIgnored, "gx-core::replace::source_ok"),
];
