//! `gx-scenario::run::engine::mutant::m1p_copytok`: the wrong compiles of the
//! M1P-6 lane (token copies, CR 707.2, 701.7a). A variant is a one-line wrong
//! branch in `gx-compile::routine::m1p_copytok` behind `toggle::on("name")`,
//! turned on while the scenario's `oracle` card table is built ([`toggle`],
//! read by `cr_compile`'s `compile_toggle`).

use super::hooks::Hooks;

group! {
    M1pCopytok;
    /// "Create N tokens that are copies of X" creates one token whatever N
    /// is: a kicked "create five of those tokens instead" makes one (wrong,
    /// CR 701.7a).
    TokenCopyMadeOnce,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it: none rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::TokenCopyMadeOnce,
    &["701.7a"],
    &["a-real-token-copy-is-made-once-or-five-times-kicked"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::TokenCopyMadeOnce, "gx-compile::routine::m1p_copytok")];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::TokenCopyMadeOnce => "token-copy-made-once",
    }
}

/// The snapshot and hook plan of one of this group's wrong compiles: a
/// program-only group runs no engine hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
