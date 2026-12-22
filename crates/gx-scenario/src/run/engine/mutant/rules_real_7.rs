// group: RulesReal7 + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_real_7`: a wrong engine of its
//! own for disguise (CR 702.168), Case "Solved" abilities (702.169), spree
//! (702.172) and gift an Octopus (702.174i), each shown on a real card
//! (#4823). Each is a cold `gx_state::mutant::on` point in `gx-core`,
//! compiled in a debug build only.

group! {
    RulesReal7;
    /// A card with disguise is not offered the face-down cast (CR 702.168c).
    DisguiseNotOffered,
    /// A disguise cast pays the printed mana cost, not {3} (CR 702.168a).
    DisguiseCastCostsPrinted,
    /// A disguised permanent turns up for its mana cost, not its disguise
    /// cost (CR 702.168d).
    DisguiseTurnsUpForManaCost,
    /// Turning a face-down permanent face up ignores continuous effects that
    /// would remove its morph or disguise ability were it face up (CR 702.168d,
    /// 702.37e).
    TurnUpIgnoresLostAbilities,
    /// A face-down cast ignores a permission to cast spells as though they had
    /// flash (CR 601.3e, 702.168a).
    FaceDownIgnoresFlashPermission,
    /// An unsolved Case's solved activated ability works (CR 702.169d).
    CaseSolvedActivatedUngated,
    /// A chosen spree mode adds nothing to the total cost (CR 702.172a).
    SpreeModeCostUnpaid,
    /// A gift goes to the seat after the chosen player (CR 702.174i).
    GiftToNextSeat,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DisguiseNotOffered, "disguise-face-down-unoffered"),
    (M::DisguiseCastCostsPrinted, "disguise-cast-costs-printed"),
    (M::DisguiseTurnsUpForManaCost, "disguise-turns-up-for-mana-cost"),
    (M::TurnUpIgnoresLostAbilities, "turn-up-ignores-lost-abilities"),
    (M::FaceDownIgnoresFlashPermission, "face-down-cast-ignores-flash-permission"),
    (M::CaseSolvedActivatedUngated, "case-solved-activated-ungated"),
    (M::SpreeModeCostUnpaid, "spree-mode-cost-unpaid"),
    (M::GiftToNextSeat, "gifted-seat-is-next"),
];

/// No row is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DisguiseNotOffered,
        &["702.168c"],
        &["a-real-disguise-card-is-offered-a-face-down-cast-and-a-plain-card-is-not"],
    ),
    (
        M::DisguiseCastCostsPrinted,
        &["702.168a"],
        &["a-real-disguise-card-cast-face-down-costs-three-and-has-ward"],
    ),
    (
        M::DisguiseTurnsUpForManaCost,
        &["702.168d"],
        &["a-real-disguised-permanent-turns-up-for-its-disguise-cost"],
    ),
    (
        M::TurnUpIgnoresLostAbilities,
        &["702.168d"],
        &["a-real-disguised-creature-without-abilities-cannot-turn-face-up"],
    ),
    (
        M::FaceDownIgnoresFlashPermission,
        &["601.3e"],
        &["a-real-flash-permission-reaches-a-face-down-disguise-cast"],
    ),
    (
        M::CaseSolvedActivatedUngated,
        &["702.169d"],
        &["an-unsolved-real-case-has-no-solved-activated-ability-to-use"],
    ),
    (
        M::SpreeModeCostUnpaid,
        &["702.172"],
        &[
            "a-real-spree-spell-adds-the-cost-of-each-chosen-mode",
            "a-real-spree-spell-is-castable-when-one-mode-can-be-paid",
            "a-real-spree-spell-offers-only-the-mode-whose-colour-can-be-paid",
            "a-real-spree-spell-is-castable-when-a-reduction-pays-for-the-mode",
        ],
    ),
    (
        M::GiftToNextSeat,
        &["702.174i"],
        &["a-real-gift-an-octopus-gives-the-chosen-player-an-eight-eight"],
    ),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::DisguiseNotOffered, "gx-core::control::cast"),
    (M::DisguiseCastCostsPrinted, "gx-core::control::cast"),
    (M::DisguiseTurnsUpForManaCost, "gx-core::control::special"),
    (M::TurnUpIgnoresLostAbilities, "gx-core::control::special"),
    (M::FaceDownIgnoresFlashPermission, "gx-core::control::cast"),
    (M::CaseSolvedActivatedUngated, "gx-core::control::activate"),
    (M::SpreeModeCostUnpaid, "gx-core::control::cast"),
    (M::GiftToNextSeat, "gx-core::exec"),
];
