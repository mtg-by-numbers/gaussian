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
];

pub const HOMES: &[(M, &str)] = &[
    (M::SetAdds, "gx-compile::effects"),
    (M::RegisterSwapped, "gx-compile::effects"),
    (M::RegisterReused, "gx-compile::routine"),
    (M::NeverEnds, "gx-compile::effects"),
    (M::AddOfEntry, "gx-compile::effects"),
    (M::NameWordsUnread, "gx-compile::routine"),
    (M::NameIsTheSources, "gx-compile::filter"),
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
    }
}
