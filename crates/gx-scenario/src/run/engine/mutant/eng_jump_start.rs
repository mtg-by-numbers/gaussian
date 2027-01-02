// group: EngJumpStart + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_jump_start`: wrong engines for
//! jump-start (CR 702.133a). Each variant turns on a cold
//! `gx_state::mutant::on` point in `gx-core`'s cast origin that breaks one half
//! of what the id says. Compiled in a debug build only.

group! {
    EngJumpStart;
    /// A jump-start spell is cast without discarding a card (CR 702.133a).
    JumpStartNoDiscard,
    /// A spell cast with jump-start goes to its owner's graveyard when it
    /// leaves the stack, not to exile (CR 702.133a).
    JumpStartSpellNotExiled,
    /// A jump-start card gets no permission to be cast from the graveyard (wrong, CR 702.133a).
    JumpStartNotCompiled,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::JumpStartNoDiscard, "jump-start-no-discard"),
    (M::JumpStartSpellNotExiled, "jump-start-spell-not-exiled"),
];

/// The compile toggle a wrong compile of this group turns on; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::JumpStartNotCompiled => Some("jump-start-not-compiled"),
        M::JumpStartNoDiscard | M::JumpStartSpellNotExiled => None,
    }
}

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::JumpStartNotCompiled,
        &["702.133"],
        &["a-real-jump-start-spell-casts-from-the-graveyard-by-discarding-a-card"],
    ),
    (
        M::JumpStartNoDiscard,
        &["702.133"],
        &["a-real-jump-start-spell-casts-from-the-graveyard-by-discarding-a-card"],
    ),
    (
        M::JumpStartSpellNotExiled,
        &["702.133a"],
        &["a-real-jump-start-spell-is-exiled-after-it-resolves-or-is-countered"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::JumpStartNotCompiled, "gx-compile::casting::yard"),
    (M::JumpStartNoDiscard, "gx-core::control::cast::origin"),
    (M::JumpStartSpellNotExiled, "gx-core::control::cast::origin"),
];
