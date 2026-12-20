// group: ConvokeBesideMana + HOMES + SCOPED + POINTS
//! Engine points of a convoke or improvise candidate that is also a mana
//! source (CR 601.2g, 601.2h, 605.3a, 702.51a, 702.126a; #6407): what a mana
//! ability taps or sacrifices does not also tap to pay, and what it leaves
//! does.

group! {
    ConvokeBesideMana;
    /// A permanent whose mana ability sacrifices it with no `{T}` still counts
    /// its improvise or convoke unit beside that mana.
    OwnSacrificeAlsoTaps,
    /// A permanent another mana ability's cost sacrifices still counts its
    /// improvise or convoke unit.
    SacrificedVictimAlsoTaps,
    /// A permanent whose mana neither taps nor gives it up counts that mana or
    /// its tap unit, never both.
    UntappedManaEitherOr,
    /// Only the walk's own choice of what a sacrifice leg takes is counted, so
    /// a candidate it took never taps to pay.
    KeptSupplyUnchecked,
}

pub const POINTS: &[(M, &str)] = &[
    (M::OwnSacrificeAlsoTaps, "tap-pay-beside-own-sacrifice"),
    (M::SacrificedVictimAlsoTaps, "tap-pay-beside-sacrificed-victim"),
    (M::UntappedManaEitherOr, "tap-pay-either-or-untapped-mana"),
    (M::KeptSupplyUnchecked, "tap-pay-kept-supply-unchecked"),
];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OwnSacrificeAlsoTaps,
        &["702.126a", "601.2g"],
        &["a-real-improvise-artifact-sacrificed-for-its-own-mana-does-not-also-tap-to-pay"],
    ),
    (
        M::SacrificedVictimAlsoTaps,
        &["702.51a", "601.2g"],
        &["a-real-creature-sacrificed-for-mana-does-not-also-convoke"],
    ),
    (
        M::UntappedManaEitherOr,
        &["702.51a", "605.3a"],
        &["a-real-creature-whose-mana-costs-life-also-convokes"],
    ),
    (
        M::KeptSupplyUnchecked,
        &["702.51a", "601.2g"],
        &[
            "a-real-creature-a-land-could-sacrifice-convokes-beside-its-plain-mana",
            "a-real-creature-sacrificed-for-mana-does-not-also-convoke",
        ],
    ),
];
pub const HOMES: &[(M, &str)] = &[
    (M::OwnSacrificeAlsoTaps, "gx-core::control::activate::potential::coupled::exclusive"),
    (M::SacrificedVictimAlsoTaps, "gx-core::control::activate::potential::legs::kinds"),
    (M::UntappedManaEitherOr, "gx-core::control::activate::potential::coupled::exclusive"),
    (M::KeptSupplyUnchecked, "gx-core::control::cast::convoke::kept"),
];
