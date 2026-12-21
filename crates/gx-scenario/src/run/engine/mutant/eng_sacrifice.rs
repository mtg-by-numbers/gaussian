//! `gx-scenario::run::engine::mutant::eng_sacrifice`: the engine point for the
//! "whenever you sacrifice a permanent" trigger (CR 701.21a, 603.10a). A variant
//! is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngSacrifice;
    /// A sacrifice row hears every permanent that leaves the battlefield, not
    /// only the ones sacrificed: a destroyed creature triggers it (CR 701.21a).
    SacrificeHearsAnyLeave,
    /// A "sacrifice" mana trigger runs at once for every sacrifice, not only
    /// one that pays a mana ability: the one from any other sacrifice never
    /// waits on the stack (CR 605.1b, 603.3).
    ManaSacrificeAtOnceAlways,
    /// A "sacrifice" mana trigger is counted by the mana potential but not
    /// run at once: it waits on the stack while its sacrifice pays a mana
    /// ability, so the payment the listing offered cannot be made (CR 605.4a,
    /// 601.2g).
    ManaSacrificeCountedNotMade,
    /// The sacrifice rows a mana ability pended are scanned from the row
    /// after the last one run, so a row that took the place just freed is
    /// missed (CR 605.4a).
    ManaSacrificeScanFromLast,
    /// A permanent sacrificed while a mana ability is paid or resolves dies
    /// unheard: no dies or leaves ability triggers on it, only a "sacrifice"
    /// one (CR 605.3b, 700.4, 603.6c). No ledger row: only the `mana-sac`
    /// template's cases kill it (`template::SPECS`).
    ManaSacrificeDeathUnheard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SacrificeHearsAnyLeave, "sacrifice-hears-any-leave"),
    (M::ManaSacrificeAtOnceAlways, "sacrifice-mana-at-once-always"),
    (M::ManaSacrificeCountedNotMade, "sacrifice-mana-counted-not-made"),
    (M::ManaSacrificeScanFromLast, "sacrifice-mana-scan-from-last"),
    (M::ManaSacrificeDeathUnheard, "mana-sacrifice-death-unheard"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SacrificeHearsAnyLeave,
        &["603.2"],
        &["a-sacrifice-watcher-hears-a-sacrifice-and-not-a-destroy"],
    ),
    (
        M::ManaSacrificeAtOnceAlways,
        &["605.1b"],
        &["a-sacrifice-trigger-that-adds-mana-resolves-at-once-for-a-mana-ability"],
    ),
    (
        M::ManaSacrificeCountedNotMade,
        &["601.2g"],
        &["a-cast-only-a-sacrifice-trigger-and-its-source-can-pay-is-listed-and-paid"],
    ),
    (
        M::ManaSacrificeScanFromLast,
        &["605.4a"],
        &["a-sacrifice-mana-trigger-that-sacrifices-another-permanent-runs-the-trigger-it-pends"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SacrificeHearsAnyLeave, "gx-core::trigger::program"),
    (M::ManaSacrificeAtOnceAlways, "gx-core::trigger::observe"),
    (M::ManaSacrificeCountedNotMade, "gx-core::trigger::observe"),
    (M::ManaSacrificeScanFromLast, "gx-core::control::activate::mana_trigger"),
    (M::ManaSacrificeDeathUnheard, "gx-core::trigger::observe"),
];
