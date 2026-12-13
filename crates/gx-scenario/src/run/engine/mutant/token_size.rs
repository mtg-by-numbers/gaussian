// group: TokenSize + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::token_size`: engine points for a token
//! whose size is a number read as it is made (CR 111.3, 608.2h, 707.2), wrong
//! branches behind `gx_state::mutant::on("name")` in `gx-core::exec::faces`.
//! Compiled in a debug build only.

group! {
    TokenSize;
    /// The size is taken once the token has entered, so the number counts the
    /// token too: two creatures make a 3/3, and a count of none still leaves
    /// a 1/1 (CR 111.3, 608.2h).
    TokenSizeReadLate,
    /// A token copy drops the patch the original's size lives in, so the copy
    /// has the face's printed size, not the original's (CR 707.2, 111.3).
    TokenSizeNotCopied,
    /// A batch that ceases a token or copy with a patch (a seat's departure
    /// does) pends none of its triggers, so a leaves-the-battlefield trigger
    /// of the ceased token is lost (CR 603.10a, 608.2h).
    CeasedTokenTriggerLost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TokenSizeReadLate, "token-size-read-late"),
    (M::TokenSizeNotCopied, "token-size-not-copied"),
    (M::CeasedTokenTriggerLost, "ceased-token-trigger-lost"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TokenSizeReadLate,
        &["608.2h"],
        &[
            "a-token-made-with-a-count-keeps-its-size-when-the-count-changes",
            "a-token-made-with-a-size-of-zero-dies-at-once",
        ],
    ),
    (
        M::TokenSizeNotCopied,
        &["707.2"],
        &["a-copy-of-a-sized-token-has-the-same-size"],
    ),
    (
        M::CeasedTokenTriggerLost,
        &["608.2h"],
        &["a-sized-token-leaving-with-its-owner-is-looked-back-at"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TokenSizeReadLate, "gx-core::exec::faces"),
    (M::TokenSizeNotCopied, "gx-core::exec::faces"),
    (M::CeasedTokenTriggerLost, "gx-core::act::commit"),
];
