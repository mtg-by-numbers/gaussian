// group: ManaNamedCost + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::mana_named_cost`: the wrong compile of mana that is spent on a named cost,
//! as foretelling a card or an equip ability (CR 106.6), behind `toggle::on("name")` ([`toggle`] names it); debug
//! builds only.

group! {
    ManaNamedCost;
    /// Mana for a named cost beside other things does not pay that cost (wrong, CR 106.6).
    Lost,
}

/// The toggle name a wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::Lost => "mana-named-cost-lost",
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::Lost, &["106.6"], &[
            "a-real-acolytes-mana-pays-disturb-costs-instants-and-sorceries",
            "a-real-augurs-mana-foretells-a-card-and-pays-instants-and-sorceries",
            "a-real-class-lets-creatures-pay-instants-sorceries-and-class-levels",
            "a-real-dragoons-mana-pays-equipment-spells-and-equip-abilities",
            "a-real-gossips-mana-pays-face-down-spells-and-turns-creatures-up",
            "a-real-gossips-mana-turns-a-creature-face-up",
            "a-real-peepers-mana-pays-enchantments-doors-and-turning-up",
            "a-real-peepers-mana-unlocks-a-door",
            "a-real-room-adds-red-mana-for-rooms-and-doors-in-the-first-main-phase",
            "a-real-ronins-life-pays-equipment-spells-and-equip-abilities-once-a-turn",
            "a-real-stones-second-mana-pays-power-up-abilities-only",
            "a-real-zealots-second-mana-turns-permanents-face-up-only",
            "two-real-drones-pay-a-cost-with-c-as-a-trigger-resolves",
    ]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::Lost, "gx-compile::routine::mana"),
];
