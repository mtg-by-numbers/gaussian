// group: M1pMyriad + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::m1p_myriad`: the wrong compiles of
//! myriad (CR 702.116a). A variant is a one-line wrong branch in `gx-compile`
//! behind `toggle::on("name")`, turned on while the scenario's `oracle` card
//! table is built ([`toggle`] names it).

#![allow(clippy::enum_variant_names)]

group! {
    M1pMyriad;
    /// The defending player is offered a token too, as if every opponent were
    /// asked (wrong, CR 702.116a).
    MyriadCopiesDefender,
    /// The tokens are never exiled at end of combat (wrong, CR 702.116a).
    MyriadTokensStay,
    /// Each token gets its own delayed exile (wrong, CR 702.116a, 603.7a).
    MyriadExilePerToken,
    /// A granted myriad compiles to an inert row that never triggers (wrong,
    /// CR 702.116a, 113.10).
    MyriadGrantDropped,
    /// Each token is paired with the next seat in the order made, so the copies
    /// a token doubler adds attack another seat (wrong, CR 702.116a, 614.1a).
    MyriadPairsByPosition,
    /// A token a replacement adds in the batch, which is not a copy, is read as
    /// one: it takes a seat by its place in the batch and nobody is asked
    /// (wrong, CR 702.116a, 508.4).
    MyriadExtrasAreCopies,
    /// Myriad separates copies from extra tokens by name, so a non-copy extra
    /// token sharing the source's name is read as a copy (wrong, CR 702.116a,
    /// 111.4, 614.1a).
    MyriadCopiesByName,
    /// A token attacks its player and nobody is offered that player's
    /// planeswalkers (wrong, CR 702.116a, 508.4).
    MyriadWalkerNotOffered,
    /// A token a replacement adds neither attacks nor is exiled (wrong, CR
    /// 702.116a, 614.6).
    MyriadAddedTokenLeftOut,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MyriadCopiesDefender,
        &["702.116", "702.116a"],
        &["a-real-myriad-creature-makes-a-token-for-each-other-opponent"],
    ),
    (
        M::MyriadTokensStay,
        &["702.116", "702.116a"],
        &["a-real-myriad-creature-makes-a-token-for-each-other-opponent"],
    ),
    (
        M::MyriadExilePerToken,
        &["702.116", "702.116a"],
        &["a-real-myriad-creature-makes-two-copies-for-two-opponents"],
    ),
    (
        M::MyriadGrantDropped,
        &["702.116", "702.116a"],
        &["a-creature-granted-myriad-by-a-static-copies-for-each-other-opponent"],
    ),
    (
        M::MyriadPairsByPosition,
        &["702.116a", "614.1a"],
        &["a-myriad-copy-under-a-token-doubler-attacks-the-seat-of-its-original"],
    ),
    (
        M::MyriadExtrasAreCopies,
        &["702.116a", "614.1a"],
        &["a-myriad-extra-token-is-not-a-copy-and-attacks-and-leaves-with-the-copies"],
    ),
    (
        M::MyriadCopiesByName,
        &["702.116a", "111.4", "614.1a"],
        &["a-myriad-extra-token-sharing-the-sources-name-is-not-a-copy"],
    ),
    (
        M::MyriadAddedTokenLeftOut,
        &["702.116a", "614.6"],
        &[
            "a-myriad-extra-token-is-not-a-copy-and-attacks-and-leaves-with-the-copies",
            "a-myriad-added-noncreature-token-is-exiled-with-the-copies-and-is-not-asked-about",
        ],
    ),
    (
        M::MyriadWalkerNotOffered,
        &["702.116a", "508.4"],
        &["a-myriad-token-may-attack-the-opponents-planeswalker"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MyriadCopiesDefender, "gx-compile::mech::myriad"),
    (M::MyriadTokensStay, "gx-compile::mech::myriad"),
    (M::MyriadExilePerToken, "gx-compile::mech::myriad"),
    (M::MyriadGrantDropped, "gx-compile::layout::granted"),
    (M::MyriadPairsByPosition, "gx-compile::mech::myriad"),
    (M::MyriadExtrasAreCopies, "gx-compile::mech::myriad"),
    (M::MyriadCopiesByName, "gx-compile::mech::myriad"),
    (M::MyriadWalkerNotOffered, "gx-compile::mech::myriad"),
    (M::MyriadAddedTokenLeftOut, "gx-compile::mech::myriad"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MyriadCopiesDefender => "myriad-copies-defender",
        M::MyriadTokensStay => "myriad-tokens-stay",
        M::MyriadExilePerToken => "myriad-exile-per-token",
        M::MyriadGrantDropped => "myriad-grant-dropped",
        M::MyriadPairsByPosition => "myriad-pairs-by-position",
        M::MyriadExtrasAreCopies => "myriad-extras-are-copies",
        M::MyriadCopiesByName => "myriad-copies-by-name",
        M::MyriadWalkerNotOffered => "myriad-walker-not-offered",
        M::MyriadAddedTokenLeftOut => "myriad-added-token-left-out",
    }
}
