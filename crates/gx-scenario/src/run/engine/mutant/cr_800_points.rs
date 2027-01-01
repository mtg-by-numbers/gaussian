// group: Cr800Points + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_800_points`: engine points for the
//! multiplayer rules (CR 800 to 806: leaving the game, the starting draw,
//! attacking several players, Free-for-All) that only a store-rewriting
//! wrong engine still proved (#6230). Each variant turns on one
//! `gx_state::mutant` point, a wrong branch where the rule is carried out. A
//! variant that replaces a fixture of the same mistake keeps that fixture's
//! name and rows. Compiled in a debug build only.

group! {
    Cr800Points;
    /// A concession in a multiplayer game ends it: every other seat but the
    /// active one leaves too (CR 800.4).
    LeaveEndsGame,
    /// A concession is a bare `SeatLeaves`: no rest of the departure is
    /// owed, so the leaver's objects stay (CR 800.4a).
    LeaverKeepsObjects,
    /// A control effect for a seat that left gives it control (CR 800.4b).
    DepartedSeatControlApplied,
    /// A departed seat's pending triggers are kept and ordered (CR 800.4d).
    DepartedTriggersKept,
    /// Combat damage is dealt to a seat that left the game (CR 800.4e).
    DamageToLeaver,
    /// A departed chooser's choice may pass to the object's controller
    /// itself (CR 800.4g).
    ControllerMayBeProxy,
    /// A choice whose decider left the game stays with the departed decider
    /// (CR 800.4h).
    ChoiceStaysWithLeaver,
    /// A departed seat's life total is still set or exchanged (CR 800.4i).
    DepartedLifeSetOrExchanged,
    /// A defending player who left the game is forgotten when reading their last-known counters (CR 800.4i).
    DepartedDefenderForgotten,
    /// The active seat's departure ends the turn (CR 800.4j).
    ActiveLeaveEndsTurn,
    /// A departed seat's "until your next turn" effects end at the next
    /// turn, not where its own turn would begin (CR 800.4m).
    LeaverRecordsEndAtNextTurn,
    /// The starting seat of a multiplayer game skips its first draw
    /// (CR 103.8c, 800.7).
    StartingSeatSkipsDraw,
    /// An attacking seat's creatures all attack one opponent, the next seat
    /// (CR 802.1, 802.2, 806.2b, 903.2).
    AttackSingleDefender,
    /// A seat attacks only its neighbours, a limited range of influence
    /// (CR 806.2a).
    AttackNeighboursOnly,
    /// A creature attacks the next opponent of the one chosen: its defending
    /// player is another seat (CR 802.2a, 802.4a, 802.4b).
    AttackShifted,
    /// A creature declared against a seat attacks the first opponent
    /// instead, so only one seat is ever defending (CR 506.2, 506.2a).
    OnlyFirstOpponentDefends,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LeaveEndsGame, "leave-ends-game"),
    (M::LeaverKeepsObjects, "leaver-keeps-objects"),
    (M::DepartedSeatControlApplied, "departed-seat-control-applied"),
    (M::DepartedTriggersKept, "departed-triggers-kept"),
    (M::DamageToLeaver, "damage-to-leaver"),
    (M::ControllerMayBeProxy, "controller-may-be-proxy"),
    (M::ChoiceStaysWithLeaver, "choice-stays-with-leaver"),
    (M::DepartedLifeSetOrExchanged, "departed-life-set-or-exchanged"),
    (M::DepartedDefenderForgotten, "departed-defender-forgotten"),
    (M::ActiveLeaveEndsTurn, "active-leave-ends-turn"),
    (M::LeaverRecordsEndAtNextTurn, "leaver-records-end-at-next-turn"),
    (M::StartingSeatSkipsDraw, "starting-seat-skips-draw"),
    (M::AttackSingleDefender, "attack-single-defender"),
    (M::AttackNeighboursOnly, "attack-neighbours-only"),
    (M::AttackShifted, "attack-shifted"),
    (M::OnlyFirstOpponentDefends, "only-first-opponent-defends"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it (a replaced fixture's rows, kept).
pub const ALL: &[(M, &[&str])] = &[
    (M::LeaveEndsGame, &["800.4"]),
    (M::LeaverKeepsObjects, &["800.4a"]),
    (M::DamageToLeaver, &["800.4e"]),
    (M::ChoiceStaysWithLeaver, &["800.4h"]),
    (M::ActiveLeaveEndsTurn, &["800.4j"]),
    (M::StartingSeatSkipsDraw, &["800.7", "103.8c"]),
    (M::AttackSingleDefender, &["802.1", "802.2", "806.2", "806.2b", "903.2"]),
    (M::AttackNeighboursOnly, &["806.2a"]),
    (M::AttackShifted, &["802.2a", "802.4a", "802.4b"]),
    (M::OnlyFirstOpponentDefends, &["506.2", "506.2a", "802.4", "806.1"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DepartedSeatControlApplied,
        &["800.4b"],
        &["a-control-effect-for-a-departed-seat-changes-nothing"],
    ),
    (M::DepartedTriggersKept, &["800.4d"], &["a-departed-seats-triggers-are-dropped"]),
    (
        M::ControllerMayBeProxy,
        &["800.4g"],
        &[
            "a-choice-passed-on-from-leaver-to-leaver-ends-with-the-last-opponent",
            "an-opponents-choice-passes-to-another-opponent-when-they-leave",
        ],
    ),
    (
        M::DepartedLifeSetOrExchanged,
        &["800.4i"],
        &["a-departed-seat-life-is-not-set-or-exchanged"],
    ),
    (
        M::DepartedDefenderForgotten,
        &["800.4i"],
        &["a-real-attacker-grows-when-its-poisoned-defending-player-leaves"],
    ),
    (
        M::LeaverRecordsEndAtNextTurn,
        &["800.4m"],
        &["a-departed-seats-next-turn-effect-lasts-until-its-turn-would-begin"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LeaveEndsGame, "gx-core::control::game"),
    (M::LeaverKeepsObjects, "gx-core::control::game"),
    (M::DepartedSeatControlApplied, "gx-view::chars"),
    (M::DepartedTriggersKept, "gx-core::control::trigger"),
    (M::DamageToLeaver, "gx-core::control::combat"),
    (M::ControllerMayBeProxy, "gx-core::control::choose::player"),
    (M::ChoiceStaysWithLeaver, "gx-core::control::replace"),
    (M::DepartedLifeSetOrExchanged, "gx-core::exec"),
    (M::DepartedDefenderForgotten, "gx-core::control::combat::defended"),
    (M::ActiveLeaveEndsTurn, "gx-core::control::game"),
    (M::LeaverRecordsEndAtNextTurn, "gx-core::control::leave::would_begin"),
    (M::StartingSeatSkipsDraw, "gx-core::control::turn"),
    (M::AttackSingleDefender, "gx-core::control::combat"),
    (M::AttackNeighboursOnly, "gx-core::control::combat"),
    (M::AttackShifted, "gx-core::control::combat"),
    (M::OnlyFirstOpponentDefends, "gx-core::control::combat"),
];
