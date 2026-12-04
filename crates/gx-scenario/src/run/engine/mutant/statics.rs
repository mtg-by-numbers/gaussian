//! `gx-scenario::run::engine::mutant::statics`: mutations for the
//! card-table words `static pump` and `static grant` (w7-static; CR 604,
//! 301.5f, 303.4m, 613.1f). Each reads the card table wrongly (`program::statics`): a
//! static's layer-7c and layer-6 parts dropped, its controller relation
//! dropped, its `other` exclusion dropped, or an attachment's bonus put on
//! its source. A fixture, never a game.

group! {
    Statics;
    /// A static's power and toughness change and keyword grant apply
    /// nothing (CR 604.1, 604.2, 613.1f).
    StaticPumpIgnored,
    /// A static's controller relation is dropped: "creatures you control"
    /// reads as every creature (CR 604.2: the effect is the one its
    /// ability describes).
    StaticHitsEveryone,
    /// "Enchanted" or "equipped" reads as the source itself (CR 301.5f,
    /// 303.4m: the attached-to filter atom).
    AttachedBonusOnSource,
    /// Attached-to filters (`Scope::Attached`, `atom::ATTACHED`) and
    /// `GET #ATTACHED` read the source itself instead of its live host
    /// (CR 301.5a, 303.4b).
    AttachedFilterIgnored,
    /// `others-yours` and `other-creatures` read as every creature of that
    /// relation, the source included (CR 604.2).
    OtherIgnored,
    /// "This spell costs {1} less to cast" applies only while its card is on
    /// the battlefield, so the spell is cast for its full cost (CR 604.5).
    SelfStaticOnlyOnBattlefield,
    /// A counted set's "other" and "other than the host" are dropped: "each
    /// other creature you control" counts its source too, and "other than the
    /// enchanted creature" counts its host (CR 611.3a, 109.2, 301.5f,
    /// 303.4m).
    CountOtherIgnored,
    /// A counted set's "untapped" is dropped: "each untapped permanent your
    /// opponents control" counts the tapped ones too (CR 110.5, 611.3a).
    CountUntappedIgnored,
    /// A counted set keeps only its type mask, relation and subtype: its
    /// keyword and its negated card types are dropped (CR 702, 205.2).
    CountFilterIgnored,
    /// A hand count reads the effect controller's hand instead of the
    /// controller of the object its source is attached to (CR 301.5f,
    /// 402.1).
    CountHandHostIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::StaticPumpIgnored, &["604.1", "604.2", "613.1f"]),
    (M::StaticHitsEveryone, &["604.2"]),
    (M::AttachedBonusOnSource, &["301.5f", "303.4m"]),
    (M::AttachedFilterIgnored, &["301.5a", "303.4b"]),
    (M::OtherIgnored, &["604.2"]),
    (M::SelfStaticOnlyOnBattlefield, &["604.5"]),
];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountOtherIgnored,
        &["613.4c", "611.3a", "301.5f", "303.4m"],
        &[
            "a-counted-pump-skips-its-own-source",
            "an-aura-counts-other-creatures-not-its-host",
        ],
    ),
    (
        M::CountUntappedIgnored,
        &["613.4c", "611.3a", "110.5"],
        &["a-counted-pump-counts-untapped-permanents"],
    ),
    (
        M::CountFilterIgnored,
        &["613.4c", "611.3a", "205.2"],
        &[
            "a-counted-pump-skips-its-own-source",
            "a-counted-pump-reads-negated-types-in-a-graveyard",
        ],
    ),
    (
        M::CountHandHostIgnored,
        &["613.4c", "611.3a", "301.5f", "402.1"],
        &["an-aura-counts-its-hosts-hand"],
    ),
];

/// The module each wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    // `Scope::Attached` compiles as the source itself (`program::statics`).
    (M::AttachedBonusOnSource, "gx-compile::filter"),
    // `atom::ATTACHED` and `GET #ATTACHED` compile as the source itself (`program::words`).
    (M::AttachedFilterIgnored, "gx-compile::filter"),
    // The count a layer-7c part multiplies is read by the walk
    // (`chars::scope::count`); "other than the host" and "its controller's
    // hand" are the compile's attached-to atom (301.5f, 303.4m) and its hand
    // segment (402.1).
    (M::CountOtherIgnored, "gx-view::derive"),
    (M::CountOtherIgnored, "gx-compile::filter"),
    (M::CountUntappedIgnored, "gx-view::derive"),
    (M::CountFilterIgnored, "gx-view::derive"),
    (M::CountHandHostIgnored, "gx-view::derive"),
    (M::CountHandHostIgnored, "gx-compile::filter"),
    // 402.1's row homes the hand at the store's segment, and the mutation
    // reads another seat's segment.
    (M::CountHandHostIgnored, "gx-state::store"),
];
