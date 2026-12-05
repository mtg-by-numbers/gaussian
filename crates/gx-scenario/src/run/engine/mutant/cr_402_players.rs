//! `gx-scenario::run::engine::mutant::cr_402_players`: wrong engines for the
//! rules whose subject is a player (CR 402.2, 305.2, 601.3e, 702.11c) and for
//! "can't be countered" (CR 101.2). The group has no hooks of its own: both
//! mutations are read off the scenario program, which serves no player rule or
//! serves every spell as counterable.

group! {
    Cr402Players;
    /// No face serves a rule of a seat, so no maximum hand size, extra land,
    /// flash grant or player hexproof is ever collected (CR 402.2, 305.2,
    /// 601.3e, 702.11c).
    PlayerRulesIgnored,
    /// Every spell can be countered: the `COUNTER` op ignores the face's
    /// "can't be countered" (CR 101.2).
    CounterIgnoresCantBe,
}

/// This group declares no rule-wide row: each wrong engine breaks one rule
/// of a seat, and other scenarios cite those ids for rules it leaves alone
/// (a plain one-land turn, a spell cast at sorcery speed). The rows
/// below name the scenarios written for it, and only an `[expect]` fact
/// counts (`run::prove`).
pub const ALL: &[(M, &[&str])] = &[];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PlayerRulesIgnored,
        &["402.2", "305.2", "601.3e", "702.11c"],
        &[
            "no-maximum-hand-size",
            "an-additional-land-each-turn",
            "cast-creature-spells-as-though-they-had-flash",
            "a-player-with-hexproof",
        ],
    ),
    (
        M::CounterIgnoresCantBe,
        &["101.2"],
        &["a-spell-that-cant-be-countered"],
    ),
];
