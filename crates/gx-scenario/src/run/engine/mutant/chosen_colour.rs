// group: ChosenColour + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::chosen_colour`: wrong lowerings of "becomes the colour of
//! your choice" (CR 608.2d, 613.1e, 611.2a), of "gains your choice of" abilities (613.1f) and of the
//! other choices of a short list (`lower::chosen`), a branch behind `toggle::on("name")` ([`toggle`]
//! names it).

group! {
    ChosenColour;
    /// Every list of the choice sets white, whatever colour was chosen (wrong, CR 608.2d, 105.3).
    EveryListWhite,
    /// "Until end of turn" lasts with no end (wrong, CR 514.2, 611.2a).
    UntilEndOfTurnNeverEnds,
    /// A colour set with no end stops in the cleanup step (wrong, CR 611.2a).
    NoEndStopsInCleanup,
    /// A choice of colours loses the white, blue and black it chose (wrong, CR 105.3, 613.1e).
    ColoursWubDropped,
    /// A choice of colours loses the red and green it chose (wrong, CR 105.3, 613.1e).
    ColoursRgDropped,
    /// The pick list offers done before any colour is chosen, so none is a legal choice
    /// (wrong, CR 105.3: at least one colour).
    ColoursNoneOffered,
    /// Whatever ability or colour was chosen, the first of the choice is taken (wrong, CR 608.2d).
    AbilityIsTheFirst,
}

const CHOSEN: &str = "a-real-becomes-the-colour-chosen-sets-that-colour-only";
const CLEANUP: &str = "a-real-becomes-the-colour-chosen-until-end-of-turn-ends-in-cleanup";
const BOTH: &str = "a-real-colours-of-your-choice-are-one-pick-list-of-the-unchosen";
const NONE: &str = "a-real-colours-of-your-choice-never-offer-done-before-a-colour";
const ABILITIES: &[&str] = &[
    "a-real-attacker-and-its-target-both-gain-the-one-chosen-ability",
    "a-real-choice-of-protection-from-artifacts-or-a-colour-is-one-pick",
    "a-real-chosen-ability-goes-to-each-creature-its-player-controls",
    "a-real-chosen-ability-with-no-end-is-kept-on-the-next-turn",
    "a-real-creature-gains-two-chosen-abilities-until-end-of-turn",
    "a-real-creature-loses-the-one-ability-chosen",
    "a-real-mana-ability-counts-the-devotion-to-the-colour-it-makes",
    "a-real-spell-pumps-its-target-and-gives-it-the-chosen-ability",
];
/// The boards of the other short lists, each with every value chosen.
const LISTS: &[&str] = &[
    "a-real-land-becomes-the-basic-land-type-chosen-until-end-of-turn",
    "a-real-artifact-makes-each-land-its-player-controls-the-basic-type-chosen",
    "a-real-land-has-the-basic-type-chosen-in-addition-to-its-own",
    "a-real-land-becomes-one-of-the-two-basic-types-its-creature-lists",
    "a-real-delayed-trigger-gives-landwalk-of-the-land-type-chosen-as-it-resolves",
    "a-real-spell-returns-every-card-of-the-permanent-type-chosen",
    "a-real-creature-has-protection-from-the-colour-or-the-colourless-chosen",
    "a-real-spell-destroys-all-enchantments-or-only-the-nonwhite-ones",
    "a-real-enchantment-has-each-player-choose-a-kind-that-phases-out-in-their-upkeep",
    "a-real-spell-exiles-each-creature-of-the-odd-or-even-mana-value-chosen",
    "a-real-ability-destroys-each-other-creature-of-the-even-mana-value-chosen",
    "a-real-spell-returns-each-creature-of-the-odd-or-even-power-chosen",
    "a-real-protection-is-from-the-colour-the-creature-s-controller-chooses",
    DIG,
];
const DIG: &str = "a-real-dig-takes-the-first-card-of-the-kind-chosen-and-puts-the-rest-at-the-bottom";
const KEEPS: &str = "a-real-becomes-the-colour-chosen-with-no-end-holds-next-turn";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::EveryListWhite, &["613.1e"], &[CHOSEN]),
    (M::UntilEndOfTurnNeverEnds, &["613.1e"], &[CLEANUP]),
    (M::NoEndStopsInCleanup, &["613.1e"], &[KEEPS]),
    (M::ColoursWubDropped, &["613.1e"], &[BOTH]),
    (M::ColoursRgDropped, &["613.1e"], &[BOTH]),
    (M::ColoursNoneOffered, &["613.1e"], &[NONE]),
    (
        M::AbilityIsTheFirst,
        &["113.1a", "702.16b", "700.5"],
        ABILITIES,
    ),
    (
        M::AbilityIsTheFirst,
        &[
            "305.7", "603.7c", "110.4a", "701.8b", "702.26a", "107.1", "208.3", "701.20b",
            "702.16b",
        ],
        LISTS,
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::EveryListWhite, "gx-front::lower::chosen"),
    (M::UntilEndOfTurnNeverEnds, "gx-front::lower::chosen"),
    (M::NoEndStopsInCleanup, "gx-front::lower::chosen"),
    (M::ColoursWubDropped, "gx-front::lower::chosen"),
    (M::ColoursRgDropped, "gx-front::lower::chosen"),
    (M::ColoursNoneOffered, "gx-compile::routine::choose_among"),
    (M::AbilityIsTheFirst, "gx-front::lower::chosen"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::EveryListWhite => "chosen-colour-arm-white",
        M::UntilEndOfTurnNeverEnds => "chosen-colour-duration-dropped",
        M::NoEndStopsInCleanup => "chosen-colour-indefinite-eot",
        M::ColoursWubDropped => "chosen-colours-wub-dropped",
        M::ColoursRgDropped => "chosen-colours-rg-dropped",
        M::ColoursNoneOffered => "chosen-colours-none-offered",
        M::AbilityIsTheFirst => "chosen-ability-is-the-first",
    }
}
