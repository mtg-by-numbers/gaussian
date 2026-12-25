// group: EngAutopayJudged + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_autopay_judged`: the engine points of automatic payment's
//! steps that the payment judge checks (CR 601.2g, 601.2h, 118.3; #6746). Compiled in a debug build
//! only.

group! {
    EngAutopayJudged;
    /// Automatic payment gives up a source or an object the rest of the payment needs, though
    /// another pick pays, and the play is undone (wrong, CR 601.2g, 601.2h, 118.3).
    AutopayJudgeUnasked,
    /// Automatic payment spends the last point of life without asking (wrong, CR 119.4, 704.5a).
    AutopaySpendsTheLastLife,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AutopayJudgeUnasked, "autopay-judge-unasked"),
    (M::AutopaySpendsTheLastLife, "autopay-spends-the-last-life"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AutopayJudgeUnasked,
        &["601.2g", "602.2b", "118.3"],
        &["the-payer-gives-up-for-mana-the-creature-the-cost-cannot-take"],
    ),
    (
        M::AutopaySpendsTheLastLife,
        &["601.2g", "119.4"],
        &["the-payer-leaves-the-last-life-to-the-player"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::AutopayJudgeUnasked,
        "gx-core::control::activate::sacrifice::auto",
    ),
    (
        M::AutopaySpendsTheLastLife,
        "gx-core::control::activate::sacrifice::auto",
    ),
];
