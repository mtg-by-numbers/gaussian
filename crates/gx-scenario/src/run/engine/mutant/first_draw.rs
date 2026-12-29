// group: FirstDraw + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::first_draw`: wrong engines of the rule that has a player
//! reveal the first card they draw in a turn (CR 121.2, 701.20a, 607.2d).

group! {
    FirstDraw;
    /// A rule for the player's own turns shows the first card of every turn (wrong, CR 102.1).
    FirstDrawOfAnyTurnShown,
    /// Only one permanent has the card revealed, however many have such a rule (wrong, CR 607.2d).
    OneSourceShowsTheDraw,
    /// A player who may reveal the card does so without being asked (wrong, CR 701.20a).
    DrawShownUnasked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FirstDrawOfAnyTurnShown, "first-draw-any-turn"),
    (M::OneSourceShowsTheDraw, "first-draw-one-source"),
    (M::DrawShownUnasked, "first-draw-unasked"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FirstDrawOfAnyTurnShown,
        &["607.2d"],
        &["a-real-idol-shows-the-first-card-of-its-players-own-turns"],
    ),
    (
        M::OneSourceShowsTheDraw,
        &["607.2d"],
        &[
            "two-real-enchantments-and-an-idol-show-one-card-and-each-of-them-triggers",
            "two-real-judges-and-a-miracle-each-ask-once-about-one-card",
        ],
    ),
    (
        M::DrawShownUnasked,
        &["607.2d"],
        &[
            "a-real-judge-lets-its-player-show-the-first-card-of-any-turn",
            "a-real-judge-asks-between-the-two-draws-that-one-was-replaced-by",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FirstDrawOfAnyTurnShown, "gx-core::trigger::miracle"),
    (M::OneSourceShowsTheDraw, "gx-core::trigger::miracle"),
    (M::DrawShownUnasked, "gx-core::trigger::miracle"),
];
