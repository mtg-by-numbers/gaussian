// group: AnyNumberLower + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::any_number_lower`: wrong lowerings of
//! "any number of target" words on real cards (Part of #5754), behind
//! `gx_front::toggle::on("name")`.

group! {
    AnyNumberLower;
    /// A kicked branch's "any number of target" word keeps only one target
    /// (wrong, CR 702.33d, 601.2c).
    KickedAnyNumberKeepsOne,
    /// A kicked branch's "any number of target" word requires at least one
    /// target, merging slot 0 with the required unkicked target (wrong, CR
    /// 702.33d, 601.2c).
    KickedAnyNumberMinOne,
    /// A total cap on an any-number word is not kept, nor "with different names" or "with equal
    /// toughness" (CR 601.2c, 201.2b).
    TotalDropped,
    /// A total of mana value is read as one of power, and the reverse (CR 601.2c).
    TotalPropSwapped,
    /// A written cap is one more than it says (CR 601.2c).
    TotalCapPlusOne,
    /// A cap of the cast X is read as 0 (CR 601.2c, 107.3m).
    TotalCapXZero,
    /// Cards "from a single graveyard" may stand in any graveyards (CR 601.2c).
    OneGraveyardDropped,
    /// Targets of different players may be of one player, and "any other target" the first one
    /// again (CR 601.2c, 115.3).
    TargetsApartDropped,
    /// "One or more target creatures become red": none of them may be chosen (CR 601.2c).
    OneOrMoreMayBeNone,
    /// "For each color, up to one target card of that color": each may be of any colour (CR 601.2c).
    OneForEachAnyQuality,
    /// "Instead 7 damage to each of them": the amount is divided as before (CR 608.2c).
    DividedInsteadIgnored,
    /// An optional additional cost no keyword names kicks the spell (CR 702.33d).
    OptionalCostIsAKicker,
    /// A spell whose optional additional cost was paid does what it does unpaid (CR 118.8b).
    OptionalCostBuysNothing,
}

const KICKED: &str = "a-real-kicked-spell-gives-any-number-of-creatures-indestructible";
const KICKED_ZERO: &str = "a-real-kicked-any-number-spell-casts-with-no-creature";
const KICKED_ONE: &str = "a-real-kicked-any-number-spell-offers-done-with-one-creature";
const MV8: &str = "a-real-sorcery-targets-allies-with-total-mana-value-eight-or-less";
const POW10: &str = "a-real-sorcery-targets-creature-cards-with-total-power-ten-or-less";
const XCAP: &str =
    "a-real-creature-destroys-artifacts-and-enchantments-of-total-mana-value-x-or-less";
const MV10: &str = "a-real-graveyard-creature-returns-artifacts-of-total-mana-value-ten-or-less";

const THREE: &str = "three-real-targets-from-one-graveyard-are-chosen-only-where-three-stand";
const UP_TO_TWO: &str = "a-real-up-to-two-target-word-takes-both-from-the-first-ones-graveyard";

const NAMES: &str = "a-real-spell-returns-cards-with-different-names-alone";
const PLAYERS: &str = "a-real-tiered-spell-destroys-creatures-of-different-players";
const COLOURS: &str = "a-real-spell-returns-one-card-as-each-colour";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on `[expect]`.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::KickedAnyNumberKeepsOne, &["702.33d"], &[KICKED]),
    (
        M::KickedAnyNumberMinOne,
        &["702.33d"],
        &[KICKED_ZERO, KICKED_ONE],
    ),
    (
        M::TotalDropped,
        &["601.2c"],
        &[MV8, POW10, XCAP, MV10, NAMES, PLAYERS],
    ),
    (M::OneForEachAnyQuality, &["601.2c"], &[COLOURS]),
    (M::TotalPropSwapped, &["601.2c"], &[MV8, POW10, XCAP, MV10]),
    (M::TotalCapPlusOne, &["601.2c"], &[MV8, MV10]),
    (M::TotalCapXZero, &["601.2c"], &[XCAP]),
    (M::OneGraveyardDropped, &["601.2c"], &[THREE, UP_TO_TWO]),
    (
        M::TargetsApartDropped,
        &["601.2c"],
        &[
            "two-targets-of-different-players-are-never-both-of-one",
            "two-targets-of-different-players-that-one-player-now-controls-are-both-illegal",
            "any-other-target-is-never-the-first-player-again",
            "one-target-card-of-each-graveyard-is-chosen-at-most",
            "one-or-more-target-creatures-are-each-chosen-once",
        ],
    ),
    (
        M::OneOrMoreMayBeNone,
        &["601.2c"],
        &["one-or-more-target-creatures-are-each-chosen-once"],
    ),
    (
        M::DividedInsteadIgnored,
        &["601.2d"],
        &["a-real-divided-amount-is-dealt-whole-to-each-target-instead"],
    ),
    (
        M::OptionalCostIsAKicker,
        &["702.33d"],
        &["a-real-spell-with-its-optional-additional-cost-paid-is-no-kicked-spell"],
    ),
    (
        M::OptionalCostBuysNothing,
        &["601.2b"],
        &[
            "a-real-spell-does-more-only-if-its-optional-sacrifice-was-made",
            "a-real-spell-lets-red-creatures-deal-damage-if-its-optional-mana-was-paid",
        ],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::KickedAnyNumberKeepsOne, "gx-front::lower::kicker_branch"),
    (M::KickedAnyNumberMinOne, "gx-front::lower::kicker_branch"),
    (M::TotalDropped, "gx-front::lower::lanes::m1_t4"),
    (M::TotalPropSwapped, "gx-front::lower::lanes::m1_t4"),
    (M::TotalCapPlusOne, "gx-front::lower::lanes::m1_t4"),
    (M::TotalCapXZero, "gx-front::lower::lanes::m1_t4"),
    (M::OneGraveyardDropped, "gx-front::lower::lanes::m1_t4"),
    (M::TargetsApartDropped, "gx-front::lower::lanes::m1_t4"),
    (M::OneForEachAnyQuality, "gx-front::lower::total_word"),
    (M::OneOrMoreMayBeNone, "gx-front::lower::xrun"),
    (M::DividedInsteadIgnored, "gx-front::lower::lanes::m1_t5"),
    (M::OptionalCostIsAKicker, "gx-front::lower::dedup"),
    (M::OptionalCostBuysNothing, "gx-front::lower::kicker_branch"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::KickedAnyNumberKeepsOne => "kicked-any-number-keeps-one",
        M::KickedAnyNumberMinOne => "kicked-any-number-min-one",
        M::TotalDropped => "total-dropped",
        M::TotalPropSwapped => "total-prop-swapped",
        M::TotalCapPlusOne => "total-cap-plus-one",
        M::TotalCapXZero => "total-cap-x-zero",
        M::OneGraveyardDropped => "one-graveyard-dropped",
        M::TargetsApartDropped => "targets-apart-dropped",
        M::OneForEachAnyQuality => "one-for-each-any-quality",
        M::OneOrMoreMayBeNone => "one-or-more-may-be-none",
        M::DividedInsteadIgnored => "divided-instead-ignored",
        M::OptionalCostIsAKicker => "optional-cost-is-a-kicker",
        M::OptionalCostBuysNothing => "optional-cost-buys-nothing",
    }
}
