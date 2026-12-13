// group: Mobilize + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::mobilize`: wrong engines of mobilize and
//! of the question whether a token that left was attacking (CR 702.181a,
//! 701.21a, 603.10a). Two are wrong lowerings in `gx-front` behind
//! `toggle::on("name")` ([`toggle`] names them); the third is an engine point
//! ([`POINTS`]) that reads the object's combat status after it left.

group! {
    Mobilize;
    /// Mobilize makes the attacking tokens and never sacrifices them at the
    /// end step (wrong, CR 702.181a).
    MobilizeTokensStay,
    /// Mobilize's end step sacrifices every token its controller has, not
    /// only the ones it made (wrong, CR 702.181a, 701.21a).
    MobilizeSacrificesEveryToken,
    /// A trigger about an object that left reads whether it was attacking from
    /// the slot after the move, which holds no combat status, so the answer
    /// is always no (wrong, CR 603.10a, 608.2h).
    WasAttackingReadNow,
}

const SWEPT: &str = "a-real-token-that-died-attacking-draws-a-card-for-its-controller";
const WARRIORS: &str = "a-real-mobilize-creature-makes-attacking-warriors-that-leave-at-the-end-step";

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::WasAttackingReadNow, "was-attacking-read-now")];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::MobilizeTokensStay, &["702.181a"], &[WARRIORS]),
    (M::MobilizeSacrificesEveryToken, &["702.181a"], &[WARRIORS]),
    (M::WasAttackingReadNow, &["702.181a"], &[SWEPT]),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MobilizeTokensStay, "gx-front::lower::mech::kw3::mobilize"),
    (M::MobilizeSacrificesEveryToken, "gx-front::lower::mech::kw3::mobilize"),
    (M::WasAttackingReadNow, "gx-core::exec::choice"),
];

/// The wrong-lowering toggle a variant turns on while the oracle card table
/// is built (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::MobilizeTokensStay => Some("mobilize-tokens-stay"),
        M::MobilizeSacrificesEveryToken => Some("mobilize-sacrifices-every-token"),
        M::WasAttackingReadNow => None,
    }
}
