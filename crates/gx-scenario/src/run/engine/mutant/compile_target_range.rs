// group: CompileTargetRange + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::compile_target_range`: the wrong lowerings of a target
//! word with a lowest and a highest number, or of one target a player (CR 601.2c, 115.3), each a `toggle::on("name")`
//! branch in `gx_front::lower::total_word` ([`toggle`]).

#![allow(clippy::enum_variant_names)]

group! {
    CompileTargetRange;
    /// The lowest number is read as none: the first target may be left out (wrong,
    /// CR 601.2c).
    RangeMinimumZero,
    /// A later target of the word may be an earlier one again (wrong, CR 115.3, 601.2c).
    RangePlaceMayRepeat,
    /// The highest number is the only one: every place must be filled (wrong, CR 601.2c).
    RangeExactAtItsMaximum,
    /// "For each player, target ... that player controls": a player with nothing legal is passed over
    /// (wrong, CR 601.2c, 603.3d).
    EachPlayerTargetOptional,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RangeMinimumZero,
        &["601.2c"],
        &[
            "a-real-one-or-two-target-spell-asks-for-one-target-and-may-stop-after-it",
            "a-real-one-to-three-target-spell-may-stop-after-its-first-or-second-target",
            "a-real-triggers-one-or-two-target-word-is-chosen-as-it-goes-on-the-stack",
        ],
    ),
    (
        M::RangePlaceMayRepeat,
        &["601.2c"],
        &[
            "a-real-one-or-two-target-spell-asks-for-one-target-and-may-stop-after-it",
            "a-real-spell-damages-each-of-one-or-two-targets-of-any-kind",
            "a-real-triggers-one-or-two-target-word-is-chosen-as-it-goes-on-the-stack",
        ],
    ),
    (
        M::RangeExactAtItsMaximum,
        &["601.2c"],
        &[
            "a-real-one-or-two-target-spell-asks-for-one-target-and-may-stop-after-it",
            "a-real-one-to-three-target-spell-may-stop-after-its-first-or-second-target",
        ],
    ),
    (
        M::EachPlayerTargetOptional,
        &["601.2c", "702.11b", "603.3d"],
        &[
            "a-real-theft-takes-the-permanent-it-targets-of-each-opponent",
            "a-real-theft-is-not-cast-while-an-opponent-has-nothing-to-take",
            "a-real-theft-is-not-cast-while-an-opponents-only-permanent-has-hexproof",
            "a-real-horror-goads-a-creature-of-each-opponent",
            "a-real-horror-goads-nothing-while-an-opponent-has-no-creature",
            "a-real-horror-goads-for-the-opponents-still-in-the-game",
        ],
    ),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RangeMinimumZero, "gx-front::lower::total_word"),
    (M::RangePlaceMayRepeat, "gx-front::lower::total_word"),
    (M::RangeExactAtItsMaximum, "gx-front::lower::total_word"),
    (M::EachPlayerTargetOptional, "gx-front::lower::total_word"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::RangeMinimumZero => "range-minimum-zero",
        M::RangePlaceMayRepeat => "range-place-may-repeat",
        M::RangeExactAtItsMaximum => "range-exact-at-its-maximum",
        M::EachPlayerTargetOptional => "each-player-target-optional",
    }
}
