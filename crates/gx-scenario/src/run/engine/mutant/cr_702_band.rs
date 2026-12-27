// group: Cr702Band + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_702_band`: wrong engines for banding
//! (CR 508.1e, 702.22c, 702.22d, 702.22h, 702.22i, 702.22j, 702.22k). Each
//! variant turns on a cold `gx_state::mutant::on` point in `gx-core`. Compiled
//! in a debug build only.

group! {
    Cr702Band;
    /// Attackers of different targets may share a band (CR 702.22d).
    BandTargetIgnored,
    /// A band takes any number of creatures without banding (CR 702.22c).
    BandTakesAnyPlain,
    /// A leader's bandmates include attackers already in a band (CR 508.1e).
    BandTakesBanded,
    /// The leader is the highest row, not the lowest (CR 508.1e).
    BandLeaderNotLowest,
    /// A block on one band member blocks that member only (CR 702.22h).
    BlockStaysOnOneMember,
    /// An effect that makes one band member blocked blocks that member only
    /// (CR 702.22i).
    EffectBlocksOneMember,
    /// An attacker blocked by a creature with banding is still assigned by its
    /// controller instead of the defending player (CR 702.22j).
    BandingAttackerAssignIgnored,
    /// A blocker blocking a creature with banding is still assigned by its
    /// controller instead of the active player (CR 702.22k).
    BandingBlockerAssignIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BandTargetIgnored, "band-target-ignored"),
    (M::BandTakesAnyPlain, "band-takes-any-plain"),
    (M::BandTakesBanded, "band-takes-banded"),
    (M::BandLeaderNotLowest, "band-leader-not-lowest"),
    (M::BlockStaysOnOneMember, "band-block-not-spread"),
    (M::EffectBlocksOneMember, "band-blocked-not-spread"),
    (M::BandingAttackerAssignIgnored, "banding-attacker-assign-ignored"),
    (M::BandingBlockerAssignIgnored, "banding-blocker-assign-ignored"),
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
        M::BandTakesAnyPlain,
        &["508.1e"],
        &["a-band-takes-creatures-with-banding-and-one-without"],
    ),
    (
        M::BandTakesBanded,
        &["508.1e"],
        &["a-band-takes-creatures-with-banding-and-one-without"],
    ),
    (
        M::BandLeaderNotLowest,
        &["508.1e"],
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
    (
        M::BandingAttackerAssignIgnored,
        &["702.22j"],
        &[
            "a-real-banding-blocker-lets-the-defender-assign-attacker-damage",
            "a-real-banding-blocker-keeps-the-damage-of-a-creature-that-could-pass-it",
            "a-real-banding-blocker-lets-the-defender-pass-the-damage-on-to-itself",
            "a-real-banding-blocker-lets-the-defender-divide-the-planeswalkers-share",
        ],
    ),
    (
        M::BandingBlockerAssignIgnored,
        &["702.22k"],
        &["a-real-attacking-band-lets-the-attacker-assign-blocker-damage"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BandTargetIgnored, "gx-core::control::combat"),
    (M::BandTakesAnyPlain, "gx-core::control::combat"),
    (M::BandTakesBanded, "gx-core::control::combat"),
    (M::BandLeaderNotLowest, "gx-core::control::combat"),
    (M::BlockStaysOnOneMember, "gx-core::control::combat"),
    (M::EffectBlocksOneMember, "gx-core::exec::enter_blocking"),
    (M::BandingAttackerAssignIgnored, "gx-core::control::combat"),
    (M::BandingBlockerAssignIgnored, "gx-core::control::combat"),
];
