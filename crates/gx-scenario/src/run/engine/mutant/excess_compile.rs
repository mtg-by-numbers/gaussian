// group: ExcessCompile + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::excess_compile`: the wrong compiles of "the excess damage
//! dealt this way" (CR 120.10, 608.2c), behind `gx_compile::toggle::on("name")`.

group! {
    ExcessCompile;
    /// The excess damage of the whole turn is read, so a second resolution counts the first one's
    /// again (wrong, CR 608.2c).
    ExcessOfTheWholeTurn,
    /// The excess damage dealt to every object is read where the text names one (wrong, CR 120.10).
    ExcessOfEveryObject,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on `[expect]`.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExcessOfTheWholeTurn,
        &["120.10"],
        &["a-real-second-hit-of-the-turn-counts-its-own-excess-damage"],
    ),
    (
        M::ExcessOfEveryObject,
        &["120.10"],
        &["a-real-fight-counts-the-excess-damage-of-the-other-creature-alone"],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::ExcessOfTheWholeTurn, "gx-compile::routine::excess"),
    (M::ExcessOfEveryObject, "gx-compile::routine::excess"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ExcessOfTheWholeTurn => "excess-of-the-whole-turn",
        M::ExcessOfEveryObject => "excess-of-every-object",
    }
}
