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

/// The module each wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    // `Scope::Attached` compiles as the source itself (`program::statics`).
    (M::AttachedBonusOnSource, "gx-compile::filter"),
    // `atom::ATTACHED` and `GET #ATTACHED` compile as the source itself (`program::words`).
    (M::AttachedFilterIgnored, "gx-compile::filter"),
];

