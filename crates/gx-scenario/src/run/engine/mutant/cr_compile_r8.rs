//! `gx-scenario::run::engine::mutant::cr_compile_r8`: wrong lowerings for the
//! rules chunk r8 (CR 719.1), the rules chunk r24 (echo, CR 702.30a) and
//! the rules sub-orch run 31 (rebound, CR 702.88a) and run 37 (explore, CR
//! 701.44a; amass, CR 701.47a). A
//! variant is a one-line wrong branch in `gx-front` or `gx-compile` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table
//! is built ([`toggle`] names it).

group! {
    CrCompileR8;
    /// The lowering reads a Prototype card as a normal one, so the real-card
    /// program serves no prototyped face and the prototyped cast is never
    /// offered (CR 719.1).
    PrototypeLowersAsNormal,
    /// Echo's "sacrifice it unless you pay" drops the sacrifice, so a
    /// declined payment keeps the permanent (wrong, CR 702.30a).
    EchoSacrificeDropped,
    /// A face with an echo trigger enters without the echo entry flag, so no
    /// "echo due" mark is written and its echo never triggers (wrong, CR
    /// 702.30a).
    EchoEntryFlagDropped,
    /// Echo's resolution re-test reads only the source's controller, so a
    /// permanent that left the battlefield with its echo trigger waiting is
    /// still asked to pay (wrong, CR 702.30a, 603.4, 400.7).
    EchoDepartedSourceDue,
    /// A rebound face compiles without rebound, so the spell resolves into
    /// its owner's graveyard (wrong, CR 702.88a).
    ReboundNotCompiled,
    /// A disguise face compiles without the disguise keyword bit, so the
    /// face-up permanent does not have it (wrong, CR 702.168a).
    DisguiseBitNotCompiled,
    /// Explore puts the +1/+1 counter on the permanent when it reveals a land
    /// too (wrong, CR 701.44a).
    ExploreLandCounted,
    /// Explore never puts a revealed nonland card into the graveyard, even
    /// when its controller says yes (wrong, CR 701.44a).
    ExploreNeverBins,
    /// Amass makes the 0/0 Army token even when an Army is already there
    /// (wrong, CR 701.47a).
    AmassTokenAlways,
    /// Amass puts no +1/+1 counters on the chosen Army (wrong, CR 701.47a).
    AmassCountersDropped,
    /// The chosen Army does not become the amass subtype (wrong, CR 701.47a).
    AmassTypeNotAdded,
    /// Amass omits the battlefield zone filter and counts Army cards in hand
    /// or other off-battlefield zones (wrong, CR 109.2, 701.47a).
    AmassCountsOffBattlefield,
    /// Connive puts a +1/+1 counter for each card discarded, lands too (wrong,
    /// CR 701.50a, 701.50e).
    ConniveCountsLands,
    /// A permanent that has left the battlefield does not connive at all: its
    /// last controller neither draws nor discards (wrong, CR 701.50c).
    ConniveNeedsPermanent,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PrototypeLowersAsNormal,
        &["719.1"],
        &["a-real-prototype-card-casts-prototyped"],
    ),
    (
        M::EchoSacrificeDropped,
        &["702.30", "702.30a"],
        &["a-real-echo-creature-is-sacrificed-unless-its-echo-is-paid"],
    ),
    (
        M::EchoEntryFlagDropped,
        &["702.30", "702.30a"],
        &["a-real-echo-creature-is-sacrificed-unless-its-echo-is-paid"],
    ),
    (
        M::EchoDepartedSourceDue,
        &["702.30a"],
        &["a-real-echo-trigger-asks-nothing-once-its-permanent-has-left"],
    ),
    (
        M::DisguiseBitNotCompiled,
        &["702.168a"],
        &[
            "a-real-disguise-card-cast-face-up-has-disguise",
            "a-second-real-disguise-card-cast-face-up-has-disguise",
        ],
    ),
    (
        M::ReboundNotCompiled,
        &["702.88", "702.88a"],
        &[
            "a-real-rebound-spell-is-exiled-and-cast-again-at-the-next-upkeep",
            "a-real-rebound-spell-not-cast-stays-in-exile",
        ],
    ),
    (
        M::ExploreLandCounted,
        &["701.44", "701.44a"],
        &["a-real-explore-puts-a-revealed-land-into-the-hand"],
    ),
    (
        M::ExploreNeverBins,
        &["701.44a"],
        &["a-real-explore-of-a-nonland-gives-a-counter-and-may-bin-it"],
    ),
    (
        M::AmassTokenAlways,
        &["701.47a"],
        &["a-real-amass-grows-the-army-you-control-and-adds-the-type"],
    ),
    (
        M::AmassCountersDropped,
        &["701.47", "701.47a"],
        &[
            "a-real-amass-creates-an-army-then-adds-counters",
            "a-real-amass-grows-the-army-you-control-and-adds-the-type",
        ],
    ),
    (
        M::AmassTypeNotAdded,
        &["701.47a"],
        &["a-real-amass-grows-the-army-you-control-and-adds-the-type"],
    ),
    (
        M::AmassCountsOffBattlefield,
        &["701.47a"],
        &["a-real-amass-ignores-an-army-off-the-battlefield"],
    ),
    (
        M::ConniveCountsLands,
        &["701.50e"],
        &["a-real-connive-a-land-discard-puts-no-counter"],
    ),
    (
        M::ConniveNeedsPermanent,
        &["701.50c"],
        &["a-real-connive-by-a-gone-permanent-still-draws-and-discards"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PrototypeLowersAsNormal, "gx-front::lower"),
    (M::EchoSacrificeDropped, "gx-front::lower::mech::kw2::echo"),
    (M::EchoEntryFlagDropped, "gx-compile::enter"),
    (M::EchoDepartedSourceDue, "gx-compile::routine::flow::row::echo"),
    (M::ReboundNotCompiled, "gx-compile::mech"),
    (M::DisguiseBitNotCompiled, "gx-compile::mech"),
    (M::ExploreLandCounted, "gx-compile::routine::seam::explore"),
    (M::ExploreNeverBins, "gx-compile::routine::seam::explore"),
    (M::AmassTokenAlways, "gx-front::lower::tokens"),
    (M::AmassCountersDropped, "gx-compile::routine::seam::amass"),
    (M::AmassTypeNotAdded, "gx-compile::routine::seam::amass"),
    (
        M::AmassCountsOffBattlefield,
        "gx-compile::routine::seam::amass",
    ),
    (M::ConniveCountsLands, "gx-compile::routine::keyword_act"),
    (M::ConniveNeedsPermanent, "gx-compile::routine::keyword_act"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PrototypeLowersAsNormal => "prototype-lowers-as-normal",
        M::EchoSacrificeDropped => "echo-sacrifice-dropped",
        M::EchoEntryFlagDropped => "echo-entry-flag-dropped",
        M::EchoDepartedSourceDue => "echo-departed-source-due",
        M::ReboundNotCompiled => "rebound-not-compiled",
        M::DisguiseBitNotCompiled => "disguise-bit-not-compiled",
        M::ExploreLandCounted => "explore-land-gets-counter",
        M::ExploreNeverBins => "explore-never-bins",
        M::AmassTokenAlways => "amass-token-always",
        M::AmassCountersDropped => "amass-counters-dropped",
        M::AmassTypeNotAdded => "amass-type-not-added",
        M::AmassCountsOffBattlefield => "amass-counts-off-battlefield",
        M::ConniveCountsLands => "connive-counts-lands",
        M::ConniveNeedsPermanent => "connive-needs-permanent",
    }
}
