// group: GivenKeyword + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::given_keyword`: keywords and land types that an ability gives
//! (CR 613.1d, 613.1f): protection that keeps some Auras (CR 702.16n), prowess (CR 702.108a), every
//! basic land type (CR 305.7), and equip once each turn (CR 602.5b). Compiled in a debug build only.

group! {
    GivenKeyword;
    /// The protection an Aura gives removes that Aura (CR 702.16n).
    RemovesItsOwnAura,
    /// It keeps every other Aura too (CR 702.16c, 702.16n).
    KeepsOtherAuras,
    /// Given prowess is a word and triggers nothing (CR 702.108a).
    ProwessIsAWord,
    /// "Every basic land type" leaves the last one out (CR 305.7).
    BasicTypesButOne,
    /// "Only once each turn" of an equip ability is dropped (CR 602.5b).
    EquipAgain,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[(M::KeepsOtherAuras, "protection-keeps-other-auras")];

/// None is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RemovesItsOwnAura,
        &["702.16n"],
        &[
            "a-real-auras-protection-from-its-own-colour-removes-the-other-auras",
            "a-real-auras-protection-from-each-colour-leaves-every-aura",
            "a-real-auras-protection-from-the-chosen-colour-keeps-that-aura",
            "a-real-auras-protection-from-enchantments-keeps-that-aura",
        ],
    ),
    (
        M::KeepsOtherAuras,
        &["702.16n"],
        &[
            "a-real-auras-protection-from-its-own-colour-removes-the-other-auras",
            "two-real-auras-that-give-protection-from-their-colour-remove-each-other",
            "a-real-auras-protection-from-the-chosen-colour-keeps-that-aura",
            "a-real-auras-protection-from-enchantments-keeps-that-aura",
        ],
    ),
    (
        M::ProwessIsAWord,
        &["702.108a", "702.108b"],
        &[
            "a-real-legend-gives-prowess-to-its-controllers-other-creatures",
            "a-real-legends-allies-have-menace-and-prowess",
            "a-real-legend-gives-prowess-to-each-creature-of-its-controller",
            "a-real-equipment-gives-prowess-and-doubles-the-triggers-of-its-creature",
            "a-real-bestowed-merfolk-gives-prowess-and-has-it-as-a-creature",
        ],
    ),
    (
        M::BasicTypesButOne,
        &["305.7"],
        &[
            "a-real-enchantment-makes-lands-every-basic-land-type",
            "a-real-instant-makes-lands-every-basic-land-type-for-a-turn",
            "three-real-cards-make-lands-every-basic-land-type",
            "a-real-creature-alone-makes-lands-every-basic-land-type",
        ],
    ),
    (
        M::EquipAgain,
        &["602.5b"],
        &[
            "a-real-equip-ability-is-activated-once-each-turn",
            "two-real-equip-abilities-with-a-cost-are-activated-once-each-turn",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RemovesItsOwnAura, "gx-compile::granted_protection"),
    (M::KeepsOtherAuras, "gx-view::chars::protect"),
    (M::ProwessIsAWord, "gx-front::lower::grant"),
    (M::BasicTypesButOne, "gx-front::lower::cda"),
    (M::EquipAgain, "gx-compile::mech"),
];

/// The wrong-compile toggle a variant turns on while the oracle card table is built.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::KeepsOtherAuras => None,
        M::RemovesItsOwnAura => Some("protection-removes-its-own-aura"),
        M::ProwessIsAWord => Some("granted-prowess-is-a-word"),
        M::BasicTypesButOne => Some("every-basic-land-type-but-one"),
        M::EquipAgain => Some("equip-again-this-turn"),
    }
}
