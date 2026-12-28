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
    /// "Exile any number of target creatures, then return them at the next end step",
    /// read as one word of targets, exiles and returns the first place only (wrong,
    /// CR 603.7, 610.3).
    ExileWordFirstOnly,
    /// "Exile any number of target permanents, then return those cards", read as one
    /// word of targets, leaves them where they are, so nothing returns (wrong,
    /// CR 610.3, 608.2c).
    MovedWordNeverMoves,
    /// "Tap X target creatures; those creatures don't untap", read as one word of
    /// targets, holds the first place only (wrong, CR 502.3, 611.2a).
    SkipUntapWordFirstOnly,
    /// "Deals damage equal to its power to each of X target creatures", read as one word
    /// of targets, hurts the first place only (wrong, CR 120.3e, 608.2f).
    DamageWordFirstOnly,
    /// "Goad up to X target creatures" and "up to X target creatures get +X/+X", read as
    /// one word of targets, affect the first place only (wrong, CR 701.15b, 611.2c).
    ContinuousWordFirstOnly,
    /// A token copy of a card exiled as an activation cost copies the ability's
    /// source instead of the exiled card (wrong, CR 400.7j, 707.2).
    PaidCopyOfSource,
    /// The second of two "any number of target" words of one ability keeps one
    /// place, so only one object of it may be chosen (wrong, CR 601.2c, 115.1d).
    AnySecondWordOnePlace,
    /// A word of targets read inside an instruction's open batch acts on nothing,
    /// so its objects get no counter (wrong, CR 608.2f).
    BatchedWordDropped,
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
        &[
            "a-real-sorcery-returns-both-chosen-creature-cards-tapped-after-a-sacrifice",
            "a-real-aura-returns-an-aura-and-an-equipment-attached-to-its-own-creature",
            "a-real-return-of-two-cards-attached-to-the-creature-returned-before-them",
            "a-real-aura-returns-nine-equipment-attached-to-its-own-creature",
        ],
    ),
    (
        M::WordFoldSkipsSecond,
        // The X counters word of 6dbeeb49 (the 107.3 stem) is a run word since #4344: no fold.
        &["115.1a"],
        &[
            "a-real-spell-destroys-one-permanent-for-each-of-several-opponents",
            "a-real-spell-counters-three-spells-and-untaps-three-permanents",
        ],
    ),
    (
        M::ExileWordFirstOnly,
        &["603.7"],
        &["a-real-exile-of-any-number-of-targets-returns-each-at-the-next-end-step"],
    ),
    (
        M::MovedWordNeverMoves,
        &["610.3d"],
        &["a-real-combat-damage-trigger-exiles-and-returns-every-chosen-permanent"],
    ),
    (
        M::SkipUntapWordFirstOnly,
        &["502.3"],
        &["a-real-tap-of-x-targets-keeps-each-from-untapping-when-ferocious"],
    ),
    (
        M::DamageWordFirstOnly,
        &["601.2c"],
        &["a-real-x-spell-damages-each-of-its-chosen-creatures-by-its-power"],
    ),
    (
        M::ContinuousWordFirstOnly,
        &["701.15b", "107.3f"],
        &[
            "a-real-attack-trigger-goads-as-many-creatures-as-opponents-attacked",
            "a-real-trigger-pumps-each-chosen-creature-by-the-colours-among-permanents",
        ],
    ),
    (
        M::PaidCopyOfSource,
        &["400.7j", "608.2h", "707.9b"],
        &[
            "a-real-activated-ability-creates-an-artifact-token-copy-of-the-exiled-cost-card",
            "a-real-exiled-cost-card-copied-after-leaving-exile-uses-last-known-values",
        ],
    ),
    (
        M::AnySecondWordOnePlace,
        &["115.1d"],
        &["a-real-trigger-with-two-any-number-words-puts-each-counter-on-its-own-word"],
    ),
    (
        M::BatchedWordDropped,
        &["115.1d"],
        &["a-real-trigger-with-two-any-number-words-puts-each-counter-on-its-own-word"],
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
    (M::ExileWordFirstOnly, "gx-compile::routine::word"),
    (M::MovedWordNeverMoves, "gx-compile::routine::word"),
    (M::SkipUntapWordFirstOnly, "gx-compile::routine::word"),
    (M::DamageWordFirstOnly, "gx-compile::routine::word"),
    (M::ContinuousWordFirstOnly, "gx-compile::routine::word"),
    (M::PaidCopyOfSource, "gx-compile::routine::m1p_copytok"),
    (M::AnySecondWordOnePlace, "gx-front::lower::lanes::m1_t4"),
    (M::BatchedWordDropped, "gx-compile::routine::word"),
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
        M::ExileWordFirstOnly => "exile-word-first-only",
        M::MovedWordNeverMoves => "moved-word-never-moves",
        M::SkipUntapWordFirstOnly => "skip-untap-word-first-only",
        M::DamageWordFirstOnly => "damage-word-first-only",
        M::ContinuousWordFirstOnly => "continuous-word-first-only",
        M::PaidCopyOfSource => "paid-copy-of-source",
        M::AnySecondWordOnePlace => "any-second-word-one-place",
        M::BatchedWordDropped => "batched-word-dropped",
    }
}

/// The snapshot and hook plan of one of this group's wrong compiles: a
/// program-only group runs no engine hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
