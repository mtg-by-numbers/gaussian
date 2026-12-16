// group: ChosenColour + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::chosen_colour`: wrong lowerings of "becomes the colour of
//! your choice" (CR 608.2d, 613.1e, 611.2a), a branch behind `toggle::on("name")` ([`toggle`]
//! names it).

group! {
    ChosenColour;
    /// Every list of the choice sets white, whatever colour was chosen (wrong, CR 608.2d, 105.3).
    EveryListWhite,
    /// "Until end of turn" lasts with no end (wrong, CR 514.2, 611.2a).
    UntilEndOfTurnNeverEnds,
    /// A colour set with no end stops in the cleanup step (wrong, CR 611.2a).
    NoEndStopsInCleanup,
}

const CHOSEN: &str = "a-real-becomes-the-colour-chosen-sets-that-colour-only";
const CLEANUP: &str = "a-real-becomes-the-colour-chosen-until-end-of-turn-ends-in-cleanup";
const KEEPS: &str = "a-real-becomes-the-colour-chosen-with-no-end-holds-next-turn";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::EveryListWhite, &["613.1e"], &[CHOSEN]),
    (M::UntilEndOfTurnNeverEnds, &["613.1e"], &[CLEANUP]),
    (M::NoEndStopsInCleanup, &["613.1e"], &[KEEPS]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::EveryListWhite, "gx-front::lower::lanes::sb_colour"),
    (M::UntilEndOfTurnNeverEnds, "gx-front::lower::lanes::sb_colour"),
    (M::NoEndStopsInCleanup, "gx-front::lower::lanes::sb_colour"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::EveryListWhite => "chosen-colour-arm-white",
        M::UntilEndOfTurnNeverEnds => "chosen-colour-duration-dropped",
        M::NoEndStopsInCleanup => "chosen-colour-indefinite-eot",
    }
}
