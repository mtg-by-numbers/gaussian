// group: SkipThisTurn + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::skip_this_turn`: wrong lowering of a
//! "skip your draw step this turn" ability as "skip your next draw step"
//! (CR 614.10, 500.11; #7481).

group! {
    SkipThisTurn;
    /// A "skip your draw step this turn" ability lowers as "skip your next draw
    /// step" instead, so two copies used in one upkeep also skip the next
    /// turn's draw step (wrong, CR 614.10, 500.11).
    DrawStepThisTurnAsNext,
}

/// The front toggle each wrong lowering turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DrawStepThisTurnAsNext => "draw-step-this-turn-as-next",
    }
}

/// No wrong lowering here is rule-wide: claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong lowerings: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DrawStepThisTurnAsNext,
    &["614.10"],
    &[
        "a-real-two-copies-skip-this-turns-draw-step-only",
        "a-real-skip-this-turns-draw-step-does-not-skip-extra-turn",
        "a-real-skip-this-turns-draw-step-with-skipped-next-turn",
    ],
)];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[(M::DrawStepThisTurnAsNext, "gx-front::lower::misread")];
