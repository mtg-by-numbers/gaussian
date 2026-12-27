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
    /// 611.2b): another player's permanent changes hands for a moment.
    BeginsForAnyone,
    /// A duration that ends while its trigger still waits to be put on the stack is not noted (wrong, CR
    /// 611.2b, 603.3).
    ForgetsAWaitingTrigger,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReadsOnlyTheEnd, "while-source-reads-only-the-end"),
    (M::BeginsForAnyone, "while-controlled-begins-for-anyone"),
    (
        M::ForgetsAWaitingTrigger,
        "while-source-forgets-a-waiting-trigger",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const RETAPPED: &str =
    "a-real-effect-while-its-source-remains-tapped-is-lost-when-the-source-untaps-and-taps-again";
const RETURNED: &str =
    "a-real-control-effect-while-you-control-its-source-is-lost-when-the-source-is-taken-and-returned";
const PHASED: &str =
    "a-real-control-effect-is-lost-when-its-source-phases-out-and-in-before-it-begins";
const ENTERED: &str =
    "a-real-enters-control-effect-does-nothing-when-its-source-is-taken-and-comes-back";
const NOT_MINE: &str =
    "a-real-copy-of-a-control-ability-does-nothing-when-another-player-has-its-source";
const COPIED: &str = "a-real-copy-of-an-ability-whose-duration-is-over-has-a-duration-of-its-own";

const WAITING: &str = "a-real-control-effect-is-lost-when-its-source-phases-out-and-in-before-its-trigger-is-on-the-stack";

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ReadsOnlyTheEnd,
        &["611.2b"],
        &[RETAPPED, RETURNED, PHASED, COPIED, ENTERED],
    ),
    (M::BeginsForAnyone, &["611.2b"], &[NOT_MINE]),
    (M::ForgetsAWaitingTrigger, &["611.2b"], &[WAITING]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ReadsOnlyTheEnd, "gx-core::act::while_over"),
    (M::BeginsForAnyone, "gx-core::act::while_over"),
    (M::ForgetsAWaitingTrigger, "gx-core::act::while_over"),
];
