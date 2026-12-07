//! `gx-scenario::run::engine::mutant::m1p_mana`: the wrong engines of the
//! mana lanes (M1P-14, M1DB-1, M1DB-2). A wrong compile is a one-line wrong
//! branch in `gx-front` or `gx-compile` behind `toggle::on("name")`, turned on
//! while the scenario's `oracle` card table is built ([`toggle`], read by
//! `cr_compile`'s `compile_toggle`); an engine point is one in `gx-core`
//! behind `gx_state::mutant::on("name")` (`POINTS`, docs/hld/16-scenarios.md,
//! "Engine points"), compiled in a debug build only.

use super::hooks::Hooks;

group! {
    M1pMana;
    /// Mana for a creature spell of one subtype pays any spell of the
    /// subtype: a Kindred spell of it too (wrong, CR 106.6). Engine point
    /// `mana-subtype-creature-ignored` in `gx-core::control::admit`.
    DragonManaPaysAnyDragonSpell,
    /// Mana for a subtype's spells or its sources' abilities pays no ability
    /// (wrong, CR 106.6, 602.2b). Engine point `mana-ability-subtype-ignored`
    /// in `gx-core::control::admit`.
    SubtypeManaPaysNoAbility,
    /// One mana of any colour, restricted, compiles to its first colour's
    /// ability alone (wrong, CR 106.6, 106.1). Toggle `mana-any-colour-first-only`
    /// in `gx-compile::routine::mana_choices`.
    AnyColourManaWhiteOnly,
    /// The mana potential credits a source counted from the board with one
    /// unit, whatever it counts (wrong, CR 605.3b). Engine point
    /// `potential-counted-adds-one` in
    /// `gx-core::control::activate::potential::branch`.
    PotentialCountsOne,
    /// A seat's retained-mana rule is ignored as a step ends, so its unspent
    /// mana empties with the rest (wrong, CR 500.5, 106.4). Engine point
    /// `retain-mana-ignored` in `gx-core::control::step::pool`.
    RetainManaIgnored,
    /// A real card's coloured, restricted mana carries no restriction, so a
    /// {R} for creature spells pays an instant (wrong, CR 106.6). Toggle
    /// `mana-restriction-ignored` in `gx-compile::routine::mana`.
    ColouredManaPaysAnySpell,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::DragonManaPaysAnyDragonSpell,
        "mana-subtype-creature-ignored",
    ),
    (M::SubtypeManaPaysNoAbility, "mana-ability-subtype-ignored"),
    (M::PotentialCountsOne, "potential-counted-adds-one"),
    (M::RetainManaIgnored, "retain-mana-ignored"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DragonManaPaysAnyDragonSpell,
        &["106.6"],
        &["a-real-dragon-creature-mana-pays-no-kindred-spell"],
    ),
    (
        M::SubtypeManaPaysNoAbility,
        &["106.6"],
        &["mana-spent-on-a-subtype-spell-or-its-sources-ability"],
    ),
    (
        M::AnyColourManaWhiteOnly,
        &["106.6"],
        &["a-real-dragon-creature-mana-pays-no-kindred-spell"],
    ),
    (
        M::PotentialCountsOne,
        &["605.3b"],
        &["a-real-counted-mana-source-pays-what-it-counts"],
    ),
    (
        M::RetainManaIgnored,
        &["500.5", "106.4"],
        &["unspent-red-mana-stays-while-a-retain-rule-stands"],
    ),
    (
        M::ColouredManaPaysAnySpell,
        &["106.6"],
        &["a-real-red-mana-pays-only-a-creature-spell"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DragonManaPaysAnyDragonSpell, "gx-core::control::admit"),
    (M::SubtypeManaPaysNoAbility, "gx-core::control::admit"),
    (
        M::AnyColourManaWhiteOnly,
        "gx-compile::routine::mana_choices",
    ),
    (
        M::PotentialCountsOne,
        "gx-core::control::activate::potential::branch",
    ),
    (M::RetainManaIgnored, "gx-core::control::step::pool"),
    (M::ColouredManaPaysAnySpell, "gx-compile::routine::mana"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`; `None` for an engine point.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::DragonManaPaysAnyDragonSpell | M::SubtypeManaPaysNoAbility => None,
        M::AnyColourManaWhiteOnly => Some("mana-any-colour-first-only"),
        M::ColouredManaPaysAnySpell => Some("mana-restriction-ignored"),
        M::PotentialCountsOne | M::RetainManaIgnored => None,
    }
}

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
