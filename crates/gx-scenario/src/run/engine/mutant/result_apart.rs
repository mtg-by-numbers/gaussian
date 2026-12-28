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
}

pub const ALL: &[(M, &[&str])] = &[];

const LANDS: &str = "a-real-destruction-of-nonbasic-lands-gives-each-controller-a-search-for-each";
const UNTAP: &str = "a-real-put-of-revealed-lands-untaps-those-lands-alone";
const HASTE: &str = "a-real-creature-exiled-at-the-end-step-comes-back-with-haste";
const ENTER: &str = "a-real-saga-returns-three-creatures-that-enter-as-artifacts";

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::LostToTheSearch, &["608.2h"], &[LANDS]),
    (M::PutMadeNothing, &["400.7j"], &[UNTAP, HASTE]),
    (M::FirstAloneEntersAsIt, &["611.2e"], &[ENTER]),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LostToTheSearch, "gx-compile::routine::results"),
    (M::PutMadeNothing, "gx-compile::routine::results"),
    (M::FirstAloneEntersAsIt, "gx-compile::routine::flow"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::LostToTheSearch => "result-set-apart-is-empty",
        M::PutMadeNothing => "put-set-is-empty",
        M::FirstAloneEntersAsIt => "entering-first-arm-only",
    }
}
