// group: PlayerCant + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::player_cant`: the wrong compiles of "can't gain life" and
//! "can't draw cards" (CR 101.2, 119.7, 121.3); debug builds only.

group! {
    PlayerCant;
    /// "Your opponents can't gain life" binds its controller too (wrong, CR 102.3).
    PlayerCantHitsEveryPlayer,
    /// "Can't draw cards" lets the draw happen (wrong, CR 101.2, 121.3).
    PlayerCantDrawDropped,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PlayerCantHitsEveryPlayer => "player-cant-hits-every-player",
        M::PlayerCantDrawDropped => "player-cant-draw-dropped",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PlayerCantHitsEveryPlayer,
        &["101.2"],
        &["a-real-creature-stops-only-its-opponents-life-gains"],
    ),
    (
        M::PlayerCantDrawDropped,
        &["101.2"],
        &[
            "a-real-creature-stops-every-draw-and-the-draw-step",
            "a-real-enchantment-stops-draws-and-life-gains-at-once",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PlayerCantHitsEveryPlayer, "gx-compile::replace::cant"),
    (M::PlayerCantDrawDropped, "gx-compile::replace::cant"),
];
