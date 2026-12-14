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
    /// "For each artifact creature you control, create a token copy of it"
    /// makes no token (wrong, CR 707.2, 608.2f).
    TokenCopyEachLost,
    /// A granted ward carries no cost code, so the creature has the keyword and
    /// no ward trigger (wrong, CR 702.21a, 613.1f).
    GrantedWardNoCost,
    /// "For each of those creatures, create a token copy" over a word of
    /// several targets copies the first target only (wrong, CR 707.2, 608.2f).
    TokenCopyWordFirstOnly,
    /// "Return two target creature cards to the battlefield" puts the first target only
    /// (wrong, CR 110.1, 608.2b).
    PutWordFirstOnly,
    /// "A counter on each of up to X targets" and "one target for each opponent",
    /// read as one word of targets, leave out the second place (wrong, CR 608.2f).
    WordFoldSkipsSecond,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it: none rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TokenCopyMadeOnce,
        &["701.7a"],
        &["a-real-token-copy-is-made-once-or-five-times-kicked"],
    ),
    (
        M::TokenCopyEachLost,
        &["702.96a"],
        &["a-real-overload-token-copy-makes-a-copy-of-each-artifact-creature-you-control"],
    ),
    (
        M::GrantedWardNoCost,
        &["702.21a"],
        &["a-real-artifact-lord-grants-ward-two-to-other-artifacts-you-control"],
    ),
    (
        M::TokenCopyWordFirstOnly,
        &["603.7c"],
        &["a-real-spell-copies-each-of-two-targets-and-exiles-the-tokens-at-the-end-step"],
    ),
    (
        M::PutWordFirstOnly,
        &["110.1"],
        &["a-real-sorcery-returns-both-chosen-creature-cards-tapped-after-a-sacrifice"],
    ),
    (
        M::WordFoldSkipsSecond,
        &["107.3", "115.1a"],
        &[
            "a-real-x-spell-puts-a-counter-on-each-of-its-chosen-creatures",
            "a-real-spell-destroys-one-permanent-for-each-of-several-opponents",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TokenCopyMadeOnce, "gx-compile::routine::m1p_copytok"),
    (M::TokenCopyEachLost, "gx-compile::routine::m1p_copytok"),
    (M::GrantedWardNoCost, "gx-compile::layout::keyword"),
    (M::TokenCopyWordFirstOnly, "gx-compile::routine::word"),
    (M::PutWordFirstOnly, "gx-compile::routine::word"),
    (M::WordFoldSkipsSecond, "gx-compile::routine::word"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::TokenCopyMadeOnce => "token-copy-made-once",
        M::TokenCopyEachLost => "token-copy-each-lost",
        M::GrantedWardNoCost => "granted-ward-no-cost",
        M::TokenCopyWordFirstOnly => "token-copy-word-first-only",
        M::PutWordFirstOnly => "put-word-first-only",
        M::WordFoldSkipsSecond => "word-fold-skips-second",
    }
}

/// The snapshot and hook plan of one of this group's wrong compiles: a
/// program-only group runs no engine hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
