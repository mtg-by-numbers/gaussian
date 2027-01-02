// group: WhileOver + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::while_over`: the wrong engines of a "for as long as" duration that
//! ends before its effect begins (CR 611.2b). An engine point is a one-line wrong branch in
//! `gx-core::act::while_over` behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    WhileOver;
    /// Only the state of the source as the ability resolves counts (wrong, CR 611.2b).
    ReadsOnlyTheEnd,
    /// Nobody asks who controls the source as "for as long as you control" it would begin (wrong, CR
    /// 611.2b): another player's permanent changes hands for a moment, and leaves combat.
    BeginsForAnyone,
    /// A duration that ends while its trigger still waits to be put on the stack is not noted (wrong, CR
    /// 611.2b, 603.3).
    ForgetsAWaitingTrigger,
    /// An ability that taps its source again as it resolves does nothing (wrong, CR 611.2b).
    NeverBeginsAgain,
    /// A source that something else tapped again begins the duration too (wrong, CR 611.2b).
    BeginsAgainForAnything,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReadsOnlyTheEnd, "while-source-reads-only-the-end"),
    (M::BeginsForAnyone, "while-controlled-begins-for-anyone"),
    (
        M::ForgetsAWaitingTrigger,
        "while-source-forgets-a-waiting-trigger",
    ),
    (M::NeverBeginsAgain, "while-source-never-begins-again"),
    (
        M::BeginsAgainForAnything,
        "while-source-begins-again-for-anything",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const RETAPPED: &str =
    "a-real-effect-while-its-source-remains-tapped-is-lost-when-the-source-untaps-and-taps-again";
const RETURNED: &str =
    "a-real-control-effect-while-you-control-its-source-is-lost-when-the-source-is-taken-and-returned";
const BAN_RETURNED: &str =
    "a-real-effect-untap-ban-never-begins-once-its-source-was-taken-and-returned";
const PHASED: &str =
    "a-real-control-effect-is-lost-when-its-source-phases-out-and-in-before-it-begins";
const ENTERED: &str =
    "a-real-enters-control-effect-does-nothing-when-its-source-is-taken-and-comes-back";
const NOT_MINE: &str =
    "a-real-copy-of-a-control-ability-whose-source-another-player-has-leaves-its-target-attacking";
const COPIED: &str = "a-real-copy-of-an-ability-whose-duration-is-over-has-a-duration-of-its-own";

const BOTH_UNTAPPED: &str =
    "a-real-control-effect-while-you-control-its-tapped-source-is-lost-when-that-untaps-first";
const BOTH_TAKEN: &str =
    "a-real-control-effect-while-you-control-its-tapped-source-is-lost-when-that-is-taken-first";

const WAITING: &str = "a-real-control-effect-is-lost-when-its-source-phases-out-and-in-before-its-trigger-is-on-the-stack";

const OWN_TAP: &str =
    "a-real-untap-ban-begins-when-its-own-ability-taps-the-source-that-was-untapped";
const OWN_TAP_BOX: &str =
    "a-real-artifacts-untap-ban-on-itself-begins-as-its-own-ability-taps-it";
const OTHER_TAP: &str =
    "a-real-untap-ban-never-begins-when-something-else-tapped-the-source-again";

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ReadsOnlyTheEnd,
        &["611.2b"],
        &[RETAPPED, RETURNED, PHASED, COPIED, ENTERED, BOTH_UNTAPPED, BOTH_TAKEN, BAN_RETURNED],
    ),
    (M::BeginsForAnyone, &["611.2b"], &[NOT_MINE]),
    (M::ForgetsAWaitingTrigger, &["611.2b"], &[WAITING]),
    (M::NeverBeginsAgain, &["611.2b"], &[OWN_TAP, OWN_TAP_BOX]),
    (M::BeginsAgainForAnything, &["611.2b"], &[OTHER_TAP]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ReadsOnlyTheEnd, "gx-core::act::while_over"),
    (M::BeginsForAnyone, "gx-core::act::while_over"),
    (M::ForgetsAWaitingTrigger, "gx-core::act::while_over"),
    (M::NeverBeginsAgain, "gx-core::act::while_over"),
    (M::BeginsAgainForAnything, "gx-core::act::while_over"),
];
