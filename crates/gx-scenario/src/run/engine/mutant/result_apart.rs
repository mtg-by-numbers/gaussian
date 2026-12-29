// group: ResultApart + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::result_apart`: the wrong compiles of an instruction that reads
//! what an earlier one moved, past a search or a draw in between, or what a put made, or the
//! number a cost took (CR 608.2h, 400.7j, 601.2b), each a branch behind `toggle::on("name")` ([`toggle`] names it).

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
    /// The one object an instruction moved is not tested by the next one: any object does (wrong,
    /// CR 608.2c).
    MovedObjectIsNotTested,
    /// The number of objects announced for a cost is read as one (wrong, CR 601.2b).
    AnnouncedNumberIsOne,
    /// The number of objects a cost took leaves out its source, another part of it (wrong, CR 608.2h).
    AnnouncedWithoutItsSource,
    /// A copy of the object an instruction moved is a copy of the source (wrong, CR 400.7j, 707.2).
    MovedObjectIsTheSource,
    /// The one card a search put somewhere counts as none (wrong, CR 608.2c).
    OnePutCardCountsAsNone,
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
const LOOKED: &str =
    "a-real-equipment-put-from-the-top-cards-is-attached-to-a-creature-you-control";
const LOOKED_AURA: &str =
    "a-real-aura-put-from-the-top-cards-asks-for-no-attachment-after-it-entered";
const SPIRITS: &str = "a-real-spell-sacrifices-two-of-any-number-of-spirits-and-counts-both";
const COPIED: &str = "a-real-copy-of-a-spell-counts-the-spirits-sacrificed-for-the-original";
const TAPPED: &str = "a-creature-tapped-for-mana-is-also-one-of-any-number-sacrificed";
const SOURCE: &str = "a-real-ability-counts-its-source-beside-any-number-sacrificed-with-it";
const SOURCE_ALONE: &str =
    "a-real-ability-counts-its-source-alone-when-no-other-is-sacrificed";
const ROLL: &str = "a-real-die-roll-of-ten-or-more-returns-the-exiled-creatures-once-more";
const KICKED: &str = "a-real-kicked-search-makes-the-lands-it-put-creatures";
const WALKER: &str = "a-real-planeswalker-makes-the-lands-it-found-creatures";
const TYPES: &str = "a-real-discarded-card-of-two-types-makes-a-trigger-that-deals-two-damage";
const ENTER: &str = "a-real-saga-returns-three-creatures-that-enter-as-artifacts";
const SHIFTER: &str =
    "a-real-shapeshifter-becomes-the-creature-card-it-exiled-until-the-turn-ends";
const DRAGON: &str = "a-real-dragon-becomes-the-dragon-card-it-put-into-the-graveyard";
const GOD: &str = "a-real-god-makes-an-enchantment-of-the-creature-card-it-exiled";
const LEVIATHAN: &str =
    "a-real-leviathan-copies-each-card-it-exiled-at-random-until-one-is-no-land";
const ATTACKS: &str =
    "a-real-leviathan-attacks-and-exiles-the-only-land-card-then-nothing-more";
const STORM: &str = "a-real-storm-spell-makes-a-hasty-token-of-each-creature-card-it-exiled";
const NONE_LEFT: &str = "a-real-storm-spell-that-finds-no-creature-card-makes-no-token";

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::LostToTheSearch, &["608.2h"], &[LANDS]),
    (M::PutMadeNothing, &["400.7", "400.7j", "611.2c"], &[UNTAP, HASTE, RETURN, ALONE, TWO, ROLL]),
    (M::PutMadeNothing, &["608.2h"], &[KICKED, WALKER, LOOKED]),
    (M::FirstAloneEntersAsIt, &["611.2e"], &[ENTER]),
    (
        M::HowManyForWhichNumber,
        &["608.2h"],
        &[GREATEST, NONLAND, TYPES],
    ),
    (M::MovedObjectIsNotTested, &["608.2h"], &[LOOKED_AURA]),
    (M::AnnouncedNumberIsOne, &["608.2h"], &[SPIRITS, COPIED, TAPPED, SOURCE]),
    (M::AnnouncedWithoutItsSource, &["608.2h"], &[SOURCE, SOURCE_ALONE]),
    (M::MovedObjectIsTheSource, &["400.7j"], &[SHIFTER, DRAGON, GOD, LEVIATHAN, ATTACKS, STORM, NONE_LEFT]),
    (M::OnePutCardCountsAsNone, &["707.2"], &[DRAGON]),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LostToTheSearch, "gx-compile::routine::results"),
    (M::PutMadeNothing, "gx-compile::routine::results"),
    (M::FirstAloneEntersAsIt, "gx-compile::routine::flow"),
    (M::HowManyForWhichNumber, "gx-compile::routine::reflexive"),
    (M::MovedObjectIsNotTested, "gx-front::lower::result_set::kept"),
    (M::AnnouncedNumberIsOne, "gx-front::lower::lanes::paid_cast"),
    (M::AnnouncedWithoutItsSource, "gx-front::lower::lanes::paid_cast"),
    (M::MovedObjectIsTheSource, "gx-front::lower::result_set::kept"),
    (M::OnePutCardCountsAsNone, "gx-compile::routine::value"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::LostToTheSearch => "result-set-apart-is-empty",
        M::PutMadeNothing => "put-set-is-empty",
        M::FirstAloneEntersAsIt => "entering-first-arm-only",
        M::HowManyForWhichNumber => "carried-number-is-the-count",
        M::MovedObjectIsNotTested => "moved-object-is-not-tested",
        M::AnnouncedNumberIsOne => "announced-number-read-as-one",
        M::AnnouncedWithoutItsSource => "announced-count-leaves-out-the-source",
        M::MovedObjectIsTheSource => "moved-object-is-the-source",
        M::OnePutCardCountsAsNone => "one-put-card-counts-as-none",
    }
}
