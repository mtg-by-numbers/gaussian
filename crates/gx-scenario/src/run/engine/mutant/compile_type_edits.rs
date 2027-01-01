// group: CompileTypeEdits + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::compile_type_edits`: wrong compiles of an effect that
//! takes a card type, a supertype or a subtype away, that adds or sets artifact types, and
//! that switches power and toughness or sets a name (CR 205.1a, 205.1b, 205.4b, 612.8, 613.4d), each a branch behind
//! `toggle::on("name")` in `gx-compile` ([`toggle`] names it), and four engine points ([`POINTS`]):
//! what an effect makes an Aura is none (CR 303.4),
//! what is no Equipment any more stays attached (CR 301.5c, 704.5p), and what is no Aura any more
//! is put into the graveyard as one (CR 704.5m).

group! {
    CompileTypeEdits;
    /// An object that loses one card type loses all of them (wrong, CR 205.1a).
    RemovalTakesEveryType,
    /// A supertype that is taken away stays (wrong, CR 205.4b).
    SupertypeStays,
    /// A subtype that is taken away stays (wrong, CR 205.1a).
    SubtypeStays,
    /// A subtype given in addition to the others takes their place (wrong, CR 205.1b).
    AddedSubtypeReplaces,
    /// A subtype that is set keeps the old ones of its set (wrong, CR 205.1a).
    SetSubtypeAdds,
    /// Power and toughness are not switched (wrong, CR 613.4d).
    NothingSwitched,
    /// An Equipment that an effect made something else stays on its creature (wrong, CR 704.5p).
    FormerEquipmentStays,
    /// An Aura that an effect made something else is put into the graveyard once it is an
    /// enchantment again (wrong, CR 205.1a, 704.5m).
    FormerAuraIsAnAura,
    /// What an effect made an Aura with "enchant creature" is no Aura (wrong, CR 303.4).
    MadeAuraIsNoAura,
    /// An effect that sets a name leaves the one it had (wrong, CR 612.8).
    SetNameIgnored,
    /// An effect that sets a name takes the old one and gives none (wrong, CR 612.8, 201.2a).
    SetNameIsNoName,
    /// Of an object with two names one stays beside the name an effect sets (wrong, CR 612.8).
    SetNameKeepsASecond,
}

/// The `gx_state::mutant::on` name of the engine point.
pub const POINTS: &[(M, &str)] = &[
    (M::FormerEquipmentStays, "former-equipment-stays-attached"),
    (M::FormerAuraIsAnAura, "former-aura-is-an-aura"),
    (M::MadeAuraIsNoAura, "made-aura-is-no-aura"),
    (M::SetNameKeepsASecond, "set-name-keeps-a-second-name"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SetNameIgnored,
        &["612.8"],
        &[
            "a-real-aura-that-sets-a-name-makes-two-legends-one",
            "a-real-aura-that-sets-a-name-parts-two-legends-of-one-name",
            "a-real-set-name-is-shared-with-no-copy-of-the-creature",
            "a-real-set-name-gives-a-face-down-creature-a-name",
            "a-real-aura-turns-a-creature-into-a-named-citizen-with-a-mana-ability",
        ],
    ),
    (
        M::SetNameKeepsASecond,
        &["612.8"],
        &["a-real-set-name-is-the-only-name-of-a-room-with-two-doors-open"],
    ),
    (
        M::SetNameIsNoName,
        &["612.8"],
        &[
            "a-real-aura-that-sets-a-name-makes-two-legends-one",
            "a-real-set-name-is-shared-with-no-copy-of-the-creature",
            "a-real-set-name-gives-a-face-down-creature-a-name",
            "a-real-aura-turns-a-creature-into-a-named-citizen-with-a-mana-ability",
        ],
    ),
    (
        M::MadeAuraIsNoAura,
        &["701.40a"],
        &[
            "a-real-enchantment-becomes-an-aura-on-the-card-it-manifests",
            "a-real-made-aura-goes-to-the-graveyard-when-its-creature-leaves",
        ],
    ),
    (
        M::RemovalTakesEveryType,
        &["205.2b"],
        &[
            "a-real-artifact-creature-that-stops-being-an-artifact-stays-a-creature",
        ],
    ),
    (
        M::SupertypeStays,
        &["205.4b"],
        &["a-real-enchantment-takes-snow-from-every-land"],
    ),
    (
        M::SubtypeStays,
        &["704.5p"],
        &["a-real-equipment-that-becomes-a-creature-and-no-equipment-comes-off"],
    ),
    (
        M::AddedSubtypeReplaces,
        &["205.3g"],
        &["a-real-card-makes-artifacts-foods-and-they-keep-their-other-types"],
    ),
    (
        M::SetSubtypeAdds,
        &["205.1a"],
        &["a-real-aura-makes-an-equipment-a-treasure-and-nothing-else"],
    ),
    (
        M::NothingSwitched,
        &["613.4d"],
        &["a-real-switch-comes-after-a-pump-made-later"],
    ),
    (
        M::FormerEquipmentStays,
        &["704.5p"],
        &["a-real-aura-makes-an-equipment-a-treasure-and-nothing-else"],
    ),
    (
        M::FormerAuraIsAnAura,
        &["704.5m"],
        &["a-real-aura-that-became-a-treasure-stays-when-it-is-an-enchantment-again"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RemovalTakesEveryType, "gx-compile::cda"),
    (M::SupertypeStays, "gx-compile::cda"),
    (M::SubtypeStays, "gx-compile::cda"),
    (M::AddedSubtypeReplaces, "gx-compile::cda"),
    (M::SetSubtypeAdds, "gx-compile::cda"),
    (M::NothingSwitched, "gx-compile::cda"),
    (M::SetNameIgnored, "gx-compile::cda"),
    (M::SetNameIsNoName, "gx-compile::cda"),
    (M::SetNameKeepsASecond, "gx-view::chars"),
    (M::FormerEquipmentStays, "gx-view::sba_cand"),
    (M::FormerAuraIsAnAura, "gx-view::sba_cand"),
    (M::MadeAuraIsNoAura, "gx-view::sba_cand"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::RemovalTakesEveryType => Some("type-removal-takes-all"),
        M::SupertypeStays => Some("supertype-removal-ignored"),
        M::SubtypeStays => Some("subtype-removal-ignored"),
        M::AddedSubtypeReplaces => Some("other-kind-add-replaces"),
        M::SetSubtypeAdds => Some("other-kind-set-adds"),
        M::NothingSwitched => Some("switch-dropped"),
        M::SetNameIgnored => Some("name-setting-ignored"),
        M::SetNameIsNoName => Some("set-name-is-none"),
        M::FormerEquipmentStays
        | M::FormerAuraIsAnAura
        | M::MadeAuraIsNoAura
        | M::SetNameKeepsASecond => None,
    }
}
