// group: CrCompileDevotion + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_devotion`: the wrong compile
//! of a real card's own cost reduction by devotion, "costs {X} less to cast,
//! where X is your devotion to" a colour (CR 700.5, 601.2f), or of one that costs more on a condition, a
//! `toggle::on("name")` branch in `gx-compile::casting` ([`toggle`] names
//! it), turned on while the scenario's `oracle` card table is built.

group! {
    CrCompileDevotion;
    /// The record counts devotion to every colour, so a mana symbol of
    /// another colour takes generic mana off too (wrong, CR 700.5).
    DevotionReductionAnyColour,
    /// "Costs {2} more if it targets a Dragon" costs that much more for any target (wrong, CR 601.2f).
    ConditionalIncreaseAlways,
}

const OWN: &str = "a-real-devotion-cost-reduction-counts-a-hybrid-symbol-once-and-no-other-colour";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] =
    &[
        (M::DevotionReductionAnyColour, &["700.5"], &[OWN]),
        (
            M::ConditionalIncreaseAlways,
            &["601.2f"],
            &["a-spell-that-costs-more-in-the-turn-of-another-is-cast-for-seven-in-its-own"],
        ),
    ];

pub const HOMES: &[(M, &str)] = &[
    (M::DevotionReductionAnyColour, "gx-compile::casting"),
    (M::ConditionalIncreaseAlways, "gx-compile::routine::m1p_costred"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DevotionReductionAnyColour => "devotion-reduction-any-colour",
        M::ConditionalIncreaseAlways => "conditional-increase-always",
    }
}
