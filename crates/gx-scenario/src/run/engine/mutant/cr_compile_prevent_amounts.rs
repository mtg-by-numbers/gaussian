// group: CrCompilePreventAmounts + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_prevent_amounts`: wrong compiles
//! of a prevention whose amount is read as it is made, over players and objects
//! together, or from named sources (CR 615.1, 615.7, 615.11), and of damage that can't be prevented
//! (CR 615.12). A variant is a
//! one-line wrong branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompilePreventAmounts;
    /// X, or a count, is not read: one damage is prevented (wrong, CR 615.7).
    PreventNextNumberAsOne,
    /// A shield for each creature and each player leaves the players out
    /// (wrong, CR 615.11).
    PreventEachForgetsPlayers,
    /// Damage of every source is prevented, not of the named ones (wrong, CR 615.1).
    ShieldFromEverySource,
    /// A replacement of what happens to the target is one of what happens to its maker (wrong,
    /// CR 614.6).
    MadeForItsMaker,
    /// "Damage can't be prevented" is read as damage that can't be dealt (wrong, CR 615.12).
    UnpreventedAsUndealt,
    /// "Combat damage can't be prevented" covers all damage (wrong, CR 615.12).
    UnpreventedCombatWordDropped,
    /// Damage of every source can't be prevented, not of the named ones (wrong, CR 615.12).
    UnpreventedFromEverySource,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PreventNextNumberAsOne,
        &["608.2h"],
        &[
            "a-real-spell-prevents-the-next-x-damage-over-two-events",
            "a-real-spell-that-prevents-the-next-zero-damage-prevents-none",
            "a-real-ability-prevents-the-next-x-damage-to-its-target",
            "a-real-ability-prevents-as-much-damage-as-you-have-basic-land-types",
        ],
    ),
    (
        M::PreventEachForgetsPlayers,
        &["615.11"],
        &["a-real-ability-shields-each-creature-and-each-player-from-one-damage"],
    ),
    (
        M::ShieldFromEverySource,
        &["615.1"],
        &[
            "a-real-spell-prevents-all-damage-one-target-spell-would-deal",
            "a-real-x-instant-names-nine-sources-of-combat-damage",
        ],
    ),
    (
        M::MadeForItsMaker,
        &["614.6"],
        &[
            "a-real-instant-gives-its-controller-each-draw-of-its-target-this-turn",
            "a-real-instant-stops-the-life-its-target-would-gain-this-turn",
        ],
    ),
    (
        M::UnpreventedAsUndealt,
        &["615.12"],
        &[
            "a-real-spell-makes-all-damage-of-the-turn-unpreventable",
            "a-real-spell-with-no-target-still-stops-prevention",
        ],
    ),
    (
        M::UnpreventedCombatWordDropped,
        &["615.12"],
        &["a-real-beast-stops-the-prevention-of-combat-damage-only"],
    ),
    (
        M::UnpreventedFromEverySource,
        &["615.12"],
        &[
            "a-real-avatar-stops-the-prevention-of-its-own-damage-only",
            "a-real-legend-of-another-player-leaves-your-creatures-damage-preventable",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PreventNextNumberAsOne, "gx-compile::routine::shield"),
    (M::PreventEachForgetsPlayers, "gx-front::lower::replace_made"),
    (M::ShieldFromEverySource, "gx-front::lower::replace_made"),
    (M::MadeForItsMaker, "gx-compile::routine::made"),
    (M::UnpreventedAsUndealt, "gx-compile::routine::m1p_dmgrepl_any"),
    (M::UnpreventedCombatWordDropped, "gx-front::lower::replace"),
    (M::UnpreventedFromEverySource, "gx-front::lower::replace"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PreventNextNumberAsOne => "prevent-next-number-as-one",
        M::PreventEachForgetsPlayers => "prevent-each-forgets-players",
        M::ShieldFromEverySource => "shield-from-every-source",
        M::MadeForItsMaker => "made-for-its-maker",
        M::UnpreventedAsUndealt => "unprevented-as-undealt",
        M::UnpreventedCombatWordDropped => "unprevented-combat-word-dropped",
        M::UnpreventedFromEverySource => "unprevented-from-every-source",
    }
}
