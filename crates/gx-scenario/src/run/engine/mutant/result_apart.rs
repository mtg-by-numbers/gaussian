// group: ResultApart + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::result_apart`: the wrong compiles of an instruction that reads
//! what an earlier one moved, past a search or a draw in between, or what a put made (CR 608.2h,
//! 400.7j), each a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    ResultApart;
    /// What was moved is forgotten once a search has run (wrong, CR 608.2h).
    LostToTheSearch,
    /// The permanents a put made are not found by the instruction after it (wrong, CR 400.7j).
    PutMadeNothing,
    /// Of several objects returned at once, only the first enters as what the next instruction
    /// makes of them (wrong, CR 611.2e).
    FirstAloneEntersAsIt,
    /// A trigger made by a discard takes along how many cards were discarded, whichever number of
    /// them it reads (wrong, CR 608.2h).
    HowManyForWhichNumber,
}

pub const ALL: &[(M, &[&str])] = &[];

const LANDS: &str = "a-real-destruction-of-nonbasic-lands-gives-each-controller-a-search-for-each";
const UNTAP: &str = "a-real-put-of-revealed-lands-untaps-those-lands-alone";
const HASTE: &str = "a-real-creature-exiled-at-the-end-step-comes-back-with-haste";
const GREATEST: &str =
    "a-real-greatest-mana-value-of-two-discarded-cards-is-dealt-when-they-were-discarded";
const NONLAND: &str =
    "a-real-number-of-nonland-cards-discarded-is-the-most-targets-of-the-trigger-they-make";
const RETURN: &str = "a-real-creature-put-from-the-top-cards-returns-to-hand-at-your-end-step";
const ALONE: &str = "a-real-creature-put-attacking-from-the-top-cards-alone-is-indestructible";
const TWO: &str = "a-real-reanimation-of-x-cards-is-undone-at-the-end-step-for-those-still-there";
const ROLL: &str = "a-real-die-roll-of-ten-or-more-returns-the-exiled-creatures-once-more";
const TYPES: &str = "a-real-discarded-card-of-two-types-makes-a-trigger-that-deals-two-damage";
const ENTER: &str = "a-real-saga-returns-three-creatures-that-enter-as-artifacts";

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::LostToTheSearch, &["608.2h"], &[LANDS]),
    (M::PutMadeNothing, &["400.7", "400.7j", "611.2c"], &[UNTAP, HASTE, RETURN, ALONE, TWO, ROLL]),
    (M::FirstAloneEntersAsIt, &["611.2e"], &[ENTER]),
    (
        M::HowManyForWhichNumber,
        &["608.2h"],
        &[GREATEST, NONLAND, TYPES],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LostToTheSearch, "gx-compile::routine::results"),
    (M::PutMadeNothing, "gx-compile::routine::results"),
    (M::FirstAloneEntersAsIt, "gx-compile::routine::flow"),
    (M::HowManyForWhichNumber, "gx-compile::routine::reflexive"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::LostToTheSearch => "result-set-apart-is-empty",
        M::PutMadeNothing => "put-set-is-empty",
        M::FirstAloneEntersAsIt => "entering-first-arm-only",
        M::HowManyForWhichNumber => "carried-number-is-the-count",
    }
}
