// group: GivenAgainLimit + HOMES + POINTS + SCOPED
//! `gx-scenario::run::engine::mutant::given_again_limit`: wrong engine for a
//! granted once-each-turn triggered ability whose use count ignores the giver's
//! identity (CR 113.2c, 602.5c; #7510).

group! {
    GivenAgainLimit;
    /// A granted once-each-turn triggered ability records uses by instance
    /// count alone and forgets which giver granted it, so a second giver
    /// arriving after the first leaves finds no use left (wrong, CR 113.2c,
    /// 602.5c).
    GrantedLimitForgetsGiver,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::GrantedLimitForgetsGiver, "granted-limit-forgets-giver")];

/// No engine point here is rule-wide: claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::GrantedLimitForgetsGiver,
    &["113.2c", "602.5c"],
    &[
        "a-once-each-turn-ability-given-again-after-first-giver-leaves-triggers",
        "a-once-each-turn-giver-that-leaves-and-returns-grants-a-fresh-use",
        "a-printed-once-each-turn-trigger-stays-spent-beside-a-new-giver",
        "a-stolen-holder-under-a-new-controllers-giver-triggers-once",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::GrantedLimitForgetsGiver,
    "gx-view::trig_index::rebuild",
)];
