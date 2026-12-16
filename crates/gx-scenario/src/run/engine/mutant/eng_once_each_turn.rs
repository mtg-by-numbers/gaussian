// group: EngOnceEachTurn + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_once_each_turn`: engine points for
//! "you may do it, but only once each turn" on a triggered ability (CR 603.2h,
//! 603.3, 400.7); each is a wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")` (debug builds only).

group! {
    EngOnceEachTurn;
    /// Asking uses the action up, taken or not, as the ability's trigger would
    /// if the limit were the trigger's: a player who says no is not asked again
    /// (wrong, CR 603.2h).
    AskUsesActionUp,
    /// The ability resolving does not test the mark before it asks: two on the
    /// stack both ask, and the second takes the action again (wrong, CR 603.2h,
    /// 603.3).
    ResolutionSkipsTest,
    /// The mark is the card's, not the object's: every copy of the card shares one
    /// limit (wrong, CR 400.7, 603.2h).
    CopiesShareLimit,
    /// The mark is the object's alone, not its controller's: a new controller
    /// in the same turn is treated as having already taken the action (wrong,
    /// CR 603.2h, 109.5).
    ControlChangeSharesLimit,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AskUsesActionUp, "do-once-counts-the-trigger"),
    (M::ResolutionSkipsTest, "do-once-not-tested-on-resolution"),
    (M::CopiesShareLimit, "do-once-shared-by-copies"),
    (M::ControlChangeSharesLimit, "do-once-ignores-controller"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const DECLINED: &str = "a-declined-once-each-turn-action-is-asked-again-and-taken-once";
const STACKED: &str =
    "two-once-each-turn-abilities-on-the-stack-the-first-taken-leaves-the-second-nothing";
const DIED: &str =
    "a-source-that-dies-between-two-once-each-turn-abilities-still-has-its-action-taken";
const PAID: &str = "a-once-each-turn-action-with-a-payment-is-taken-when-the-payment-is-made";
const COPIES: &str = "two-copies-of-a-once-each-turn-card-each-have-their-own-limit";
const RETURNED: &str = "a-once-each-turn-permanent-that-leaves-and-returns-may-take-the-action-again";
const CONTROL: &str =
    "a-new-controller-of-a-once-each-turn-permanent-may-take-the-action-again-that-turn";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::AskUsesActionUp, &["603.2h"], &[DECLINED, PAID]),
    (M::ResolutionSkipsTest, &["603.2h"], &[STACKED, DIED]),
    (M::CopiesShareLimit, &["603.2h"], &[COPIES, RETURNED]),
    (M::ControlChangeSharesLimit, &["603.2h"], &[CONTROL]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AskUsesActionUp, "gx-core::exec"),
    (M::ResolutionSkipsTest, "gx-core::exec"),
    (M::CopiesShareLimit, "gx-core::marks"),
    (M::ControlChangeSharesLimit, "gx-core::marks"),
];
