// group: EngTapPick + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_tap_pick`: the engine points for the
//! permanents a mana ability's tap cost lists while another cost is being paid
//! (CR 601.2g, 605.3a, 118.3; #6734). Compiled in a debug build only.

group! {
    EngTapPick;
    /// The question lists every permanent the cost can tap, also those the rest
    /// of the payment needs (wrong, CR 601.2g, 118.3).
    TapPickListsEveryPermanent,
    /// The question drops a permanent on a walk that counts a cost of two taps
    /// short, though the rest of the board pays after it (wrong, CR 118.3).
    TapPickShortWalkUnsaid,
    /// The question counts the source that the enclosing ability taps itself as a way of going
    /// on, though it never lists it, and can be left with no answer (wrong, CR 118.3; #7083).
    OwnSourceIsAPick,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TapPickListsEveryPermanent, "tap-pick-lists-every-permanent"),
    (M::TapPickShortWalkUnsaid, "tap-pick-short-walk-unsaid"),
    (M::OwnSourceIsAPick, "tap-pick-counts-the-source"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TapPickListsEveryPermanent,
        &["601.2g", "605.3a"],
        &[
            "a-creature-the-rest-of-the-payment-needs-is-not-listed-to-be-tapped-for-mana",
            "two-creatures-are-tapped-for-mana-only-as-a-pair-that-leaves-the-payment",
        ],
    ),
    (
        M::TapPickShortWalkUnsaid,
        &["118.3", "601.2g"],
        &["a-creature-is-listed-to-be-tapped-for-mana-while-two-others-can-be-tapped-for-its-colour"],
    ),
    (
        M::OwnSourceIsAPick,
        &["601.2g"],
        &["a-second-creature-to-tap-is-always-offered-after-the-first"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TapPickListsEveryPermanent, "gx-core::control::activate::tap_cost::pick"),
    (M::TapPickShortWalkUnsaid, "gx-core::control::activate::tap_cost::pick"),
    (M::OwnSourceIsAPick, "gx-core::control::activate::tap_cost::pick"),
];
