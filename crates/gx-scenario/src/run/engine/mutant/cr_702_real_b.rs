// group: Cr702RealB + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_702_real_b`: a wrong engine of its own
//! for the keyword heading ids (offspring, exhaust, power-up, mobilize, station, warp)
//! that real compiled cards already show (#4823). The engine points are
//! one-line wrong branches in `gx-core` behind `gx_state::mutant::on("name")`
//! (`CoreEngine` turns the `POINTS` name on for each engine call); the rest
//! are wrong lowerings behind `toggle::on("name")` ([`toggle`] names it).
//! Compiled in a debug build only.

group! {
    Cr702RealB;
    /// The optional offspring cost asks for no mana (wrong, CR 702.175).
    OffspringCostFree,
    /// Every exhaust ability of one permanent shares a single use (wrong, CR
    /// 702.177).
    ExhaustKeyShared,
    /// A used exhaust ability is offered again once the next turn begins
    /// (wrong, CR 702.177a).
    ExhaustMarkSweptEachTurn,
    /// A power-up ability costs less on every turn, not the one its permanent
    /// entered alone (wrong, CR 702.193a).
    PowerUpCutAlways,
    /// A power-up ability never costs less (wrong, CR 702.193a).
    PowerUpCutIgnored,
    /// Mana of a type a power-up ability's cost has no more of takes nothing
    /// off its generic part (wrong, CR 702.193b, 118.7b, 118.7c).
    PowerUpExcessLost,
    /// Mobilize makes one Warrior token, whatever its N (wrong, CR 702.181).
    MobilizeOneWarrior,
    /// Station puts one charge counter, whatever the tapped creature's power
    /// (wrong, CR 702.184).
    StationOneCounter,
    /// A permanent exiled by its warp end-step trigger carries no mark, so its
    /// owner can never cast it from exile (wrong, CR 702.185).
    WarpExileUnmarked,
    /// A station static making a creature use its toughness is not read (wrong, CR 702.184c).
    StationToughnessUnread,
    /// Such a static ignores "toughness greater than power" (wrong, CR 702.184c).
    StationToughnessConditionIgnored,
    /// A station cost reads the number recorded at payment, not as it resolves (wrong, CR 608.2h).
    StationToughnessReadsPaid,
    /// A gone station creature's last-known size is read as its power (wrong, CR 608.2h, 702.184c).
    StationToughnessLkiPower,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ExhaustKeyShared, "exhaust-key-shared"),
    (M::ExhaustMarkSweptEachTurn, "exhaust-mark-swept-each-turn"),
    (M::PowerUpCutAlways, "power-up-cut-always"),
    (M::PowerUpCutIgnored, "power-up-cut-ignored"),
    (M::PowerUpExcessLost, "power-up-excess-lost"),
    (M::WarpExileUnmarked, "warp-exile-unmarked"),
    (M::StationToughnessUnread, "station-toughness-unread"),
    (
        M::StationToughnessConditionIgnored,
        "station-toughness-condition-ignored",
    ),
    (M::StationToughnessLkiPower, "station-lki-reads-power"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle` (`None` for
/// an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::OffspringCostFree => Some("offspring-cost-free"),
        M::MobilizeOneWarrior => Some("mobilize-amount-ignored"),
        M::StationOneCounter => Some("station-puts-one-counter"),
        M::StationToughnessReadsPaid => Some("station-paid-number-only"),
        _ => None,
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OffspringCostFree,
        &["702.175"],
        &["a-real-offspring-creature-paid-makes-a-one-one-token-copy"],
    ),
    (
        M::ExhaustKeyShared,
        &["702.177"],
        &["a-real-exhaust-creature-uses-each-ability-once"],
    ),
    (
        M::ExhaustMarkSweptEachTurn,
        &["702.177a"],
        &["a-real-exhaust-creature-uses-each-ability-once"],
    ),
    (
        M::PowerUpCutAlways,
        &["702.193a"],
        &["a-real-power-up-costs-less-the-turn-its-creature-entered"],
    ),
    (
        M::PowerUpCutIgnored,
        &["702.193"],
        &["a-real-power-up-costs-less-the-turn-its-creature-entered"],
    ),
    (
        M::PowerUpExcessLost,
        &["702.193b"],
        &["a-power-up-cost-loses-generic-mana-for-the-colours-it-has-no-more-of"],
    ),
    (
        M::MobilizeOneWarrior,
        &["702.181"],
        &["a-real-mobilize-creature-makes-attacking-warriors-that-leave-at-the-end-step"],
    ),
    (
        M::StationOneCounter,
        &["702.184"],
        &["a-real-station-card-takes-the-tapped-creatures-power-as-charge"],
    ),
    (
        M::WarpExileUnmarked,
        &["702.185"],
        &["a-real-warped-creature-is-exiled-at-the-end-step-and-castable-next-turn"],
    ),
    (
        M::StationToughnessUnread,
        &["702.184a", "702.184c"],
        &["a-station-counts-toughness-under-the-rule"],
    ),
    (
        M::StationToughnessConditionIgnored,
        &["702.184c"],
        &["a-station-counts-toughness-under-the-rule"],
    ),
    (
        M::StationToughnessReadsPaid,
        &["702.184c", "608.2h"],
        &["a-station-counts-toughness-under-the-rule"],
    ),
    (
        M::StationToughnessLkiPower,
        &["608.2h", "702.184c"],
        &["a-station-counts-toughness-under-the-rule"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OffspringCostFree, "gx-front::lower::mech::kw2::offspring"),
    (M::ExhaustKeyShared, "gx-core::control::activate::costs"),
    (M::ExhaustMarkSweptEachTurn, "gx-core::control::activate::costs::loyalty"),
    (M::PowerUpCutAlways, "gx-core::control::activate::costs::reduce"),
    (M::PowerUpCutIgnored, "gx-core::control::activate::costs::reduce"),
    (M::PowerUpExcessLost, "gx-core::control::activate::costs::reduce"),
    (M::MobilizeOneWarrior, "gx-front::lower::mech::kw3::mobilize"),
    (M::StationOneCounter, "gx-front::lower::mech"),
    (M::WarpExileUnmarked, "gx-core::trigger::inherent"),
    (M::StationToughnessUnread, "gx-core::control::player_rules"),
    (
        M::StationToughnessConditionIgnored,
        "gx-core::control::player_rules",
    ),
    (M::StationToughnessReadsPaid, "gx-compile::routine::arith"),
    (M::StationToughnessLkiPower, "gx-core::exec::each"),
];
