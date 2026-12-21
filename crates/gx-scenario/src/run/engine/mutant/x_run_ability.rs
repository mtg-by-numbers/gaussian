// group: XRunAbility + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::x_run_ability`: the wrong engine of an
//! "X target" run word held to eight places (CR 601.2c, 107.3, 602.2b;
//! `gx_core::control::cast::run`).

group! {
    XRunAbility;
    /// An "X target" word is held to the places its other targets leave of
    /// eight, so X is offered up to eight and no more (CR 601.2c, 107.3).
    XRunCappedAtEight,
    /// A modal spell asks the picks of its "X target" word though the word's
    /// mode was not chosen (CR 700.2c).
    RunWordOfUnchosenModePicked,
    /// A modal spell's target stage ends at the last place of its chosen modes, so the
    /// picks of an "X target" word that is not the body's last place are never asked
    /// (CR 700.2c, 601.2c).
    ModalRunWordPicksSkipped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::XRunCappedAtEight, "x-run-capped-at-eight"),
    (
        M::RunWordOfUnchosenModePicked,
        "run-word-of-unchosen-mode-picked",
    ),
    (M::ModalRunWordPicksSkipped, "modal-run-word-picks-skipped"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::XRunCappedAtEight,
        &["601.2c"],
        &[
            "a-real-x-target-ability-takes-nine-targets-past-eight-places",
            "an-x-target-ability-offers-x-up-to-its-ten-candidates",
        ],
    ),
    (
        M::RunWordOfUnchosenModePicked,
        &["700.2c"],
        &["a-real-modal-spell-asks-no-x-targets-for-the-mode-it-left-unchosen"],
    ),
    (
        M::ModalRunWordPicksSkipped,
        &["700.2c"],
        &["a-real-modal-x-target-word-takes-five-targets-past-its-mode-places"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::XRunCappedAtEight, "gx-core::control::cast::run"),
    (
        M::RunWordOfUnchosenModePicked,
        "gx-core::control::cast::modes",
    ),
    (M::ModalRunWordPicksSkipped, "gx-core::control::cast::modes"),
];
