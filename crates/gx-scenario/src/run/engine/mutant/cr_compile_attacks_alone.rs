// group: CrCompileAttacksAlone + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_attacks_alone`: the wrong
//! compile of "whenever a creature attacks alone" (CR 506.5). A variant is a
//! one-line wrong branch in `gx-compile` behind `toggle::on("name")`, turned on
//! while the scenario's `oracle` card table is built ([`toggle`] names it).

group! {
    CrCompileAttacksAlone;
    /// "Attacks alone" compiles to a plain attack row with no test of the
    /// declaration, so any attack of the creature triggers it (wrong, CR 506.5).
    AttacksAloneFiresForAnyAttack,
    /// "Attacks a player alone" asks for the only attacker of the combat (wrong, CR 508.1b).
    AloneAgainstPlayerIsAloneInCombat,
    /// "Attacks a player alone" is heard beside others that attack that player (wrong, CR 508.1b).
    AloneAgainstPlayerInCompany,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttacksAloneFiresForAnyAttack,
        &["506.5"],
        &["two-attackers-do-not-attack-alone"],
    ),
    (
        M::AloneAgainstPlayerIsAloneInCombat,
        &["508.1b"],
        &[EACH_ALONE, WALKER],
    ),
    (M::AloneAgainstPlayerInCompany, &["508.1b"], &[COMPANY]),
];

const EACH_ALONE: &str = "a-real-creature-at-each-of-two-players-attacks-each-player-alone";
const WALKER: &str = "a-real-attacker-of-a-planeswalker-is-no-company-at-its-player";
const COMPANY: &str = "a-real-pair-at-one-player-attacks-nobody-alone";

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::AttacksAloneFiresForAnyAttack,
        "gx-compile::layout::atkwith",
    ),
    (
        M::AloneAgainstPlayerIsAloneInCombat,
        "gx-compile::layout::atkwith",
    ),
    (
        M::AloneAgainstPlayerInCompany,
        "gx-compile::layout::atkwith",
    ),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AttacksAloneFiresForAnyAttack => "attacks-alone-fires-for-any-attack",
        M::AloneAgainstPlayerIsAloneInCombat => "alone-against-a-player-is-alone-in-combat",
        M::AloneAgainstPlayerInCompany => "alone-against-a-player-in-company",
    }
}
