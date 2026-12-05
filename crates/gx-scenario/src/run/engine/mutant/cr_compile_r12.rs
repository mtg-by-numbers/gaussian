//! `gx-scenario::run::engine::mutant::cr_compile_r12`: rules chunk r12's wrong compiles, the
//! wrong engines that break the producer itself (docs/hld/16-scenarios.md,
//! "Oracle faces"). A variant is a one-line wrong branch in `gx-front` or
//! `gx-compile` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it). To add one: add the
//! variant to `group!`, a `toggle` arm, a `SCOPED` row (CR ids, the scenario
//! stems that must fail on it) and a `HOMES` row, and the toggle call site.

group! {
    CrCompileR12;
    /// A card's partner ability writes no pairing, so two partners cannot
    /// both be a deck's commander (wrong, CR 702.124a, 702.124h).
    PartnerDropped,
    /// Every "partner—[text]" ability pairs as plain partner, so different
    /// texts and partner combine (wrong, CR 702.124f, 702.124i).
    PartnerTextAsPartner,
    /// A legendary Background enchantment card is not read as a Background,
    /// so it cannot be a "choose a Background" commander's pair (wrong,
    /// CR 702.124k).
    BackgroundKindDropped,
    /// A gift's instructions name the caster instead of the chosen player, so
    /// the caster gets the Food, card, Fish or Treasure (wrong, CR 702.174d,
    /// 702.174e, 702.174f, 702.174h).
    GiftToCaster,
    /// A typecycling ability draws a card instead of searching, as plain
    /// cycling does (wrong, CR 702.29e).
    TypecyclingDraws,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PartnerDropped,
        &["702.124a", "702.124h"],
        &["two-real-partner-commanders-make-a-legal-hundred-card-deck"],
    ),
    (
        M::PartnerTextAsPartner,
        &["702.124f", "702.124i"],
        &["only-the-same-partner-text-pairs-two-real-commanders"],
    ),
    (
        M::BackgroundKindDropped,
        &["702.124k"],
        &["a-real-choose-a-background-commander-pairs-only-with-a-background"],
    ),
    (
        M::GiftToCaster,
        &["702.174d", "702.174e", "702.174f", "702.174h"],
        &[
            "a-real-gift-of-a-food-gives-the-chosen-player-a-food",
            "a-real-gift-of-a-card-makes-the-chosen-player-draw",
            "a-real-gift-of-a-tapped-fish-gives-the-chosen-player-a-tapped-fish",
            "a-real-gift-of-a-treasure-gives-the-chosen-player-a-treasure",
        ],
    ),
    (
        M::TypecyclingDraws,
        &["702.29e"],
        &["a-real-basic-landcycling-card-searches-for-a-basic-land"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PartnerDropped, "gx-compile::layout::identity"),
    (M::PartnerTextAsPartner, "gx-compile::layout::identity"),
    (M::BackgroundKindDropped, "gx-compile::layout::identity"),
    (M::GiftToCaster, "gx-front::lower::filter"),
    (M::TypecyclingDraws, "gx-front::lower::cycling"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PartnerDropped => "partner-dropped",
        M::PartnerTextAsPartner => "partner-text-as-partner",
        M::BackgroundKindDropped => "background-kind-dropped",
        M::GiftToCaster => "gift-to-caster",
        M::TypecyclingDraws => "typecycling-draws",
    }
}
