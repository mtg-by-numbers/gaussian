// group: Cr702Band + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_702_band`: wrong engines for the band
//! choice at the declaration of attackers and the block spread (CR 508.1e,
//! 702.22c, 702.22d, 702.22h, 702.22i). Each
//! variant turns on a cold `gx_state::mutant::on` point in
//! `gx-core::control::combat::band`. Compiled in a debug build only.

group! {
    Cr702Band;
    /// Attackers of different targets may share a band (CR 702.22d).
    BandTargetIgnored,
    /// A band takes any number of creatures without banding (CR 702.22c).
    BandTakesAnyPlain,
    /// A block on one band member blocks that member only (CR 702.22h).
    BlockStaysOnOneMember,
    /// An effect that makes one band member blocked blocks that member only
    /// (CR 702.22i).
    EffectBlocksOneMember,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BandTargetIgnored, "band-target-ignored"),
    (M::BandTakesAnyPlain, "band-takes-any-plain"),
    (M::BlockStaysOnOneMember, "band-block-not-spread"),
    (M::EffectBlocksOneMember, "band-blocked-not-spread"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the CR ids and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BandTargetIgnored,
        &["702.22d"],
        &["a-band-attacks-one-target"],
    ),
    (
        M::BandTakesAnyPlain,
        &["702.22c"],
        &["a-band-takes-creatures-with-banding-and-one-without"],
    ),
    (
        M::BlockStaysOnOneMember,
        &["702.22h"],
        &["a-block-on-one-band-member-blocks-the-whole-band"],
    ),
    (
        M::EffectBlocksOneMember,
        &["702.22i"],
        &["an-effect-that-blocks-one-band-member-blocks-the-whole-band"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BandTargetIgnored, "gx-core::control::combat"),
    (M::BandTakesAnyPlain, "gx-core::control::combat"),
    (M::BlockStaysOnOneMember, "gx-core::control::combat"),
    (M::EffectBlocksOneMember, "gx-core::exec::enter_blocking"),
];
