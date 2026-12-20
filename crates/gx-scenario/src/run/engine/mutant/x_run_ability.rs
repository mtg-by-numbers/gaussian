// group: XRunAbility + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::x_run_ability`: the wrong engine of an
//! "X target" run word held to eight places (CR 601.2c, 107.3, 602.2b;
//! `gx_core::control::cast::run`).

group! {
    XRunAbility;
    /// An "X target" word is held to the places its other targets leave of
    /// eight, so X is offered up to eight and no more (CR 601.2c, 107.3).
    XRunCappedAtEight,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::XRunCappedAtEight, "x-run-capped-at-eight")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::XRunCappedAtEight,
    &["601.2c"],
    &[
        "a-real-x-target-ability-takes-nine-targets-past-eight-places",
        "an-x-target-ability-offers-x-up-to-its-ten-candidates",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::XRunCappedAtEight, "gx-core::control::cast::run")];
