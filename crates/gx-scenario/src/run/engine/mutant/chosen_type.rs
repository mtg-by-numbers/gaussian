// group: ChosenType + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::chosen_type`: wrong compiles of "becomes the creature type
//! of your choice" (CR 205.3m, 608.2d, 613.1d) and of a chosen card name (CR 201.4), a branch behind `toggle::on("name")` in
//! `gx-compile` ([`toggle`] names it).

group! {
    ChosenType;
    /// The part adds no type rather than setting the creature types (wrong, CR 205.3m, 613.1d).
    SetAdds,
    /// The chosen type is loaded where the part does not read it (wrong, CR 608.2d).
    RegisterSwapped,
    /// The register that holds the chosen type is taken again for the object or the set the effect
    /// is on, so another value is read as the type (wrong, CR 608.2d).
    RegisterReused,
    /// "Until end of turn" lasts with no end (wrong, CR 514.2, 611.2a).
    NeverEnds,
    /// A type added to the others is read as the one the source chose as it entered, not the choice
    /// of the resolving ability, so nothing is added (wrong, CR 205.1b, 608.2d).
    AddOfEntry,
    /// "Choose a nonland card name" offers every name (wrong, CR 201.4a).
    NameWordsUnread,
    /// "The chosen name" is read as the name of the ability's own source (wrong, CR 201.4, 607.2d).
    NameIsTheSources,
    /// "Choose a creature type other than" one offers that one too (wrong, CR 608.2d, 205.3m).
    ExceptedTypeOffered,
    /// The controller chooses the card name that another player is told to choose (wrong, CR 608.2d).
    NameChosenByController,
    /// Odd is read as even and even as odd (wrong, CR 107.1, 202.3).
    ParitySwapped,
    /// The highest number of "choose a number between .. and .." is not offered (wrong, CR 608.2d).
    HighestNumberLeftOut,
    /// "A number between 1 and .." offers 0 too (wrong, CR 614.12, 608.2d).
    LowestNumberUnread,
}

const REPLACES: &str = "a-real-becomes-the-creature-type-chosen-replaces-the-printed-types";
const HOST: &str = "a-real-aura-makes-its-creature-the-creature-type-chosen";
const EACH: &str = "a-real-type-choice-reaches-each-creature-its-player-controls";
const LAST_HOST: &str = "a-type-choice-of-an-aura-that-left-reaches-its-last-host";
const ADDED: &str = "a-real-given-ability-adds-the-chosen-creature-type-until-end-of-turn";
const ADDED_TWICE: &str = "a-real-given-ability-adds-two-chosen-creature-types-in-one-turn";
const ADDED_COPY: &str = "a-real-copy-of-a-given-ability-adds-its-own-chosen-creature-type";
const NONLAND: &str = "a-real-nonland-card-name-choice-offers-no-land";
const ON_ENTRY: &str = "a-real-name-chosen-on-entry-is-read-by-the-cast-trigger";
const MILLED: &str = "a-real-milled-card-has-the-chosen-name";
const NOT_ONE: &str = "a-real-creature-type-choice-other-than-one-type-does-not-offer-it";
const NOT_ONE_EACH: &str = "a-real-spell-makes-each-creature-the-type-chosen-other-than-one-type";
const TARGETS: &[&str] = &[
    "a-real-ability-has-its-target-player-choose-the-name-of-the-card-they-reveal",
    "a-real-creature-has-its-target-player-choose-the-name-of-the-card-they-reveal",
];
const PARITY: &[&str] = &[
    "a-god-cannot-attack-with-an-odd-number-of-counters-07e15387",
    "a-real-spell-exiles-each-creature-of-the-odd-or-even-mana-value-chosen",
    "a-real-ability-destroys-each-other-creature-of-the-even-mana-value-chosen",
    "a-real-ability-that-destroys-creatures-of-odd-mana-value-spares-its-own-source",
    "a-real-spell-returns-each-creature-of-the-odd-or-even-power-chosen",
    "a-real-spell-destroys-one-parity-then-takes-the-creatures-that-are-left",
    "a-real-choice-of-even-takes-creatures-with-no-mana-cost-and-face-down-ones",
    "a-real-attack-offers-the-revealed-card-free-only-if-its-mana-value-is-odd",
    "a-real-permission-to-cast-as-though-with-flash-turns-with-its-power-odd-or-even",
    "a-real-creature-attacks-or-blocks-only-with-an-even-number-of-counters-and-draws-on-odd",
];
const NUMBERS: &[&str] = &[
    "a-real-spell-destroys-each-creature-of-the-chosen-power-or-more-for-each-number",
    "a-real-spell-has-each-player-sacrifice-the-highest-number-of-creatures-it-offers",
    ON_ENTRY_ONE,
    ON_ENTRY_ZERO,
];
const ON_ENTRY_ONE: &str = "a-real-number-chosen-on-entry-is-each-from-the-lowest-to-the-highest";
const ON_ENTRY_ZERO: &str = "a-real-number-chosen-on-entry-may-be-zero-and-is-compared-with-the-mana-value-alone";
const CLEANUP: &str = "a-real-becomes-the-creature-type-chosen-ends-in-cleanup";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SetAdds, &["205.3m"], &[REPLACES]),
    (M::RegisterSwapped, &["205.3m"], &[REPLACES]),
    (
        M::RegisterReused,
        &["205.3m", "608.2h"],
        &[HOST, EACH, LAST_HOST],
    ),
    (M::NeverEnds, &["205.3m"], &[CLEANUP]),
    (
        M::AddOfEntry,
        &["113.10a"],
        &[ADDED, ADDED_TWICE, ADDED_COPY],
    ),
    (M::NameWordsUnread, &["201.4a"], &[NONLAND, ON_ENTRY]),
    (
        M::NameIsTheSources,
        &["201.2a", "607.2d"],
        &[MILLED, ON_ENTRY],
    ),
    (
        M::ExceptedTypeOffered,
        &["205.3m"],
        &[NOT_ONE, NOT_ONE_EACH],
    ),
    (M::NameChosenByController, &["201.2a"], TARGETS),
    (M::ParitySwapped, &["107.1", "208.1", "208.3"], PARITY),
    (M::HighestNumberLeftOut, &["107.1", "614.12"], NUMBERS),
    (M::LowestNumberUnread, &["614.12"], &[ON_ENTRY_ONE]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::SetAdds, "gx-compile::effects"),
    (M::RegisterSwapped, "gx-compile::effects"),
    (M::RegisterReused, "gx-compile::routine"),
    (M::NeverEnds, "gx-compile::effects"),
    (M::AddOfEntry, "gx-compile::effects"),
    (M::NameWordsUnread, "gx-compile::routine"),
    (M::NameIsTheSources, "gx-compile::filter"),
    (M::ExceptedTypeOffered, "gx-compile::routine::choose_type"),
    (M::NameChosenByController, "gx-compile::routine::choose_type"),
    (M::ParitySwapped, "gx-compile::filter"),
    (M::HighestNumberLeftOut, "gx-compile::routine::choose_type"),
    (M::LowestNumberUnread, "gx-compile::enter"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SetAdds => "chosen-type-set-adds",
        M::RegisterSwapped => "chosen-type-register-swapped",
        M::RegisterReused => "chosen-type-register-reused",
        M::NeverEnds => "chosen-type-indefinite",
        M::AddOfEntry => "chosen-type-add-of-entry",
        M::NameWordsUnread => "card-name-words-unread",
        M::NameIsTheSources => "chosen-name-is-the-sources-own",
        M::ExceptedTypeOffered => "excepted-type-offered",
        M::NameChosenByController => "card-name-chosen-by-controller",
        M::ParitySwapped => "odd-and-even-swapped",
        M::HighestNumberLeftOut => "chosen-number-below-the-highest",
        M::LowestNumberUnread => "chosen-number-from-zero",
    }
}
