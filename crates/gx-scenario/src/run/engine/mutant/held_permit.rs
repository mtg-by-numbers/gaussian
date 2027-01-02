// group: HeldPermit + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::held_permit`: the engine points of a
//! permission held while the card stays in exile (CR 611.2a, 609.4b, 406.3),
//! one-line wrong branches behind `gx_state::mutant::on("name")` in
//! `gx-core::control::cast::origin::permit` and the op that writes it.
//! Compiled in a debug build only.

group! {
    HeldPermit;
    /// The held permission ends with the turn, as a timed one does (CR 611.2a).
    HeldEndsWithTurn,
    /// The held permission goes to the library's owner, not the ability's
    /// controller (CR 406.3, 108.3).
    HeldForTheOwner,
    /// A held card's mana of any type pays for every card the seat casts from
    /// exile, not that card alone (CR 609.4b).
    AnyManaEverywhere,
    /// A card with no mana cost is castable for another cost of its own from a hand alone (wrong, CR 118.6a).
    NoManaCostNoWayFromAnotherZone,
    /// A rule for one free spell a turn leaves out a card with no mana cost (wrong, CR 118.6a).
    NoManaCostNotCastFreeOnceATurn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HeldEndsWithTurn, "held-permit-ends-with-turn"),
    (M::HeldForTheOwner, "held-permit-for-the-owner"),
    (
        M::AnyManaEverywhere,
        "held-permit-any-mana-everywhere",
    ),
    (M::NoManaCostNoWayFromAnotherZone, "no-mana-cost-no-way-from-another-zone"),
    (M::NoManaCostNotCastFreeOnceATurn, "no-mana-cost-not-cast-free-once-a-turn"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HeldEndsWithTurn,
        &["406.1"],
        &["a-card-exiled-from-another-library-is-cast-while-it-stays-exiled"],
    ),
    (
        M::HeldForTheOwner,
        &["406.1"],
        &["a-card-exiled-from-another-library-is-cast-while-it-stays-exiled"],
    ),
    (
        M::AnyManaEverywhere,
        &["609.4b"],
        &["a-card-exiled-from-another-library-is-cast-while-it-stays-exiled"],
    ),
    (M::NoManaCostNoWayFromAnotherZone, &["601.2f"], &["a-real-creature-with-no-mana-cost-is-cast-during-a-resolution-for-its-own-alternative-cost","a-real-creature-with-no-mana-cost-is-cast-from-a-graveyard-for-its-own-alternative-cost","a-real-creature-with-no-mana-cost-is-cast-from-exile-for-its-own-alternative-cost","a-real-creature-with-no-mana-cost-is-cast-from-the-top-of-a-library-for-its-own-alternative-cost"]),
    (M::NoManaCostNotCastFreeOnceATurn, &["601.2f"], &["a-real-sorcery-with-no-mana-cost-is-cast-free-once-a-turn-from-a-hand"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::HeldEndsWithTurn,
        "gx-core::control::cast::origin::permit",
    ),
    (M::HeldForTheOwner, "gx-core::exec::m1p_impulse"),
    (
        M::AnyManaEverywhere,
        "gx-core::control::cast::origin::permit",
    ),
    (M::NoManaCostNoWayFromAnotherZone, "gx-core::control::cast::origin"),
    (M::NoManaCostNotCastFreeOnceATurn, "gx-core::control::cast::origin::top_permit::each_turn"),
];
