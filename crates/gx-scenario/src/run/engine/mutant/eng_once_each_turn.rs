// group: EngOnceEachTurn + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_once_each_turn`: engine points for
//! "you may do it, but only once each turn" on a triggered ability (CR 603.2h,
//! 603.3, 400.7); each is a wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")` (debug builds only). And for "this ability triggers only once" (CR 603.2h, 400.7).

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
    /// An ability that triggers only once triggers only once each turn (wrong compile, CR 603.2h).
    OnceEverIsEachTurn,
    /// The one trigger of an object spends that of every object with the ability (wrong, CR 603.2h).
    OnceEverOfEveryObject,
    /// The one trigger is not remembered (wrong, CR 603.2h).
    OnceEverForgotten,
    /// A limit that the card data has and the text of the card has not holds (wrong lowering, CR 603.2).
    LimitTheTextLacks,
}

/// The toggle the wrong compile turns on in `gx_front::toggle`; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::OnceEverIsEachTurn => Some("once-ever-is-each-turn"),
        M::LimitTheTextLacks => Some("limit-the-text-lacks"),
        _ => None,
    }
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AskUsesActionUp, "do-once-counts-the-trigger"),
    (M::ResolutionSkipsTest, "do-once-not-tested-on-resolution"),
    (M::CopiesShareLimit, "do-once-shared-by-copies"),
    (M::ControlChangeSharesLimit, "do-once-ignores-controller"),
    (M::OnceEverOfEveryObject, "once-ever-is-every-objects"),
    (M::OnceEverForgotten, "once-ever-forgotten"),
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

const ONCE_EVER: &str = "a-real-creature-triggers-only-once-though-its-counter-is-gone";
const ONCE_COUNTERED: &str =
    "a-real-ability-that-triggers-only-once-is-spent-when-it-is-countered";
const STUDENT: &str = "a-real-student-whose-trigger-was-countered-triggers-again-in-a-later-turn";
const ONCE_RETURNED: &str =
    "a-real-creature-that-returns-triggers-once-more-and-so-does-its-copy";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::AskUsesActionUp, &["603.2h"], &[DECLINED, PAID]),
    (M::ResolutionSkipsTest, &["603.2h"], &[STACKED, DIED]),
    (M::CopiesShareLimit, &["603.2h"], &[COPIES, RETURNED]),
    (M::ControlChangeSharesLimit, &["603.2h"], &[CONTROL]),
    (
        M::OnceEverIsEachTurn,
        &["603.2h"],
        &[ONCE_EVER, ONCE_COUNTERED, ONCE_RETURNED],
    ),
    (
        M::OnceEverForgotten,
        &["603.2h"],
        &[ONCE_EVER, ONCE_COUNTERED, ONCE_RETURNED],
    ),
    (
        M::OnceEverOfEveryObject,
        &["603.2h"],
        &[ONCE_EVER, ONCE_RETURNED],
    ),
    (M::OnceEverOfEveryObject, &["400.7"], &[ONCE_RETURNED]),
    (M::LimitTheTextLacks, &["113.3c"], &[STUDENT]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AskUsesActionUp, "gx-core::exec"),
    (M::ResolutionSkipsTest, "gx-core::exec"),
    (M::CopiesShareLimit, "gx-core::marks"),
    (M::ControlChangeSharesLimit, "gx-core::marks"),
    (M::OnceEverIsEachTurn, "gx-front::lower::ability"),
    (M::OnceEverOfEveryObject, "gx-core::trigger"),
    (M::OnceEverForgotten, "gx-core::trigger"),
    (M::LimitTheTextLacks, "gx-front::lower::misread"),
];
