// group: CrKeywords6 + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_keywords_6`: the wrong lowerings
//! (`gx_front::toggle`) of transmute (CR 702.53a) and recover (CR 702.59a).

group! {
    CrKeywords6;
    /// A card of the same or a lower mana value may be found (wrong, CR
    /// 702.53a).
    TransmuteFindsLowerValues,
    /// The library is not shuffled after the search (wrong, CR 702.53a).
    TransmuteKeepsOrder,
    /// Activation is allowed at any time, not only as a sorcery (wrong, CR
    /// 702.53a).
    TransmuteAnyTime,
    /// A creature of any owner starts the trigger, not only yours (wrong, CR
    /// 702.59a).
    RecoverAnyOwner,
    /// A recover that is not paid leaves the card in the graveyard (wrong, CR
    /// 702.59a).
    RecoverUnpaidStays,
    /// The card returns without any payment asked (wrong, CR 702.59a).
    RecoverNoPayment,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const TRANSMUTE: &str = "a-real-transmute-card-discards-itself-to-find-a-card-of-the-same-mana-value";
const RECOVER: &str = "a-real-recover-card-pays-to-return-or-is-exiled-when-your-creature-dies";

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TransmuteFindsLowerValues, &["702.53a"], &[TRANSMUTE]),
    (M::TransmuteKeepsOrder, &["702.53a"], &[TRANSMUTE]),
    (M::TransmuteAnyTime, &["702.53a"], &[TRANSMUTE]),
    (M::RecoverAnyOwner, &["702.59a"], &[RECOVER]),
    (M::RecoverUnpaidStays, &["702.59a"], &[RECOVER]),
    (M::RecoverNoPayment, &["702.59a"], &[RECOVER]),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TransmuteFindsLowerValues, "gx-front::lower::mech::kw3::transmute"),
    (M::TransmuteKeepsOrder, "gx-front::lower::mech::kw3::transmute"),
    (M::TransmuteAnyTime, "gx-front::lower::mech::kw3::transmute"),
    (M::RecoverAnyOwner, "gx-front::lower::mech::kw3::recover"),
    (M::RecoverUnpaidStays, "gx-front::lower::mech::kw3::recover"),
    (M::RecoverNoPayment, "gx-front::lower::mech::kw3::recover"),
];

/// The wrong-lowering toggle a variant turns on while the oracle card table is
/// built.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::TransmuteFindsLowerValues => "transmute-at-most",
        M::TransmuteKeepsOrder => "transmute-no-shuffle",
        M::TransmuteAnyTime => "transmute-any-time",
        M::RecoverAnyOwner => "recover-any-owner",
        M::RecoverUnpaidStays => "recover-unpaid-stays",
        M::RecoverNoPayment => "recover-no-payment",
    }
}
