// group: EngPhasedDurations + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_phased_durations`: the engine points and the wrong
//! lowerings of what ends as a permanent phases out (CR 702.26d, 702.26f, 611.2b).

group! {
    EngPhasedDurations;
    /// A "for as long as" effect goes on after the permanent it tracks has phased out
    /// (CR 702.26f).
    SourceSeesPhasedOut,
    /// Such an effect ends at the next check, in the upkeep, and not before the permanents
    /// untap (CR 702.26f, 502.3).
    EndsAfterTheUntap,
    /// What ends because such an effect ended waits for the next check, after the permanents
    /// untap (CR 611.2b, 502.3).
    EndsOneLink,
    /// What lasts until a permanent leaves, a copy and a suspected creature among it, ends as
    /// that phases out too (CR 702.26d).
    PhasingEndsWhatStays,
    /// The Ring-bearer designation ends as the creature phases out (CR 702.26d).
    PhasingEndsRingBearer,
    /// "Until it leaves the battlefield" lowers as "for as long as it remains there"
    /// (CR 611.2a, 702.26d).
    UntilLeavesEndsToo,
    /// "For as long as it remains on the battlefield" lowers as "until it leaves", as it did
    /// before (CR 611.2b, 702.26f).
    WhileHereGoesOn,
}

const TOOK: &str = "a-real-control-effect-ends-as-its-source-phases-out";
const BOTH: &str = "a-real-control-effect-ends-as-its-source-and-what-it-took-phase-out";
const UNTAP: &str = "a-real-control-effect-ends-in-the-untap-step-its-source-phases-out-in";
const CHAIN: &str = "control-that-hangs-on-control-ends-before-the-permanents-untap";
const TAPPED: &str = "a-real-effect-ends-as-its-tapped-source-phases-out";
const BOTH_WAYS: &str = "a-real-control-effect-ends-as-its-tapped-source-phases-out";
const COUNTER: &str = "a-real-effect-ends-as-the-creature-whose-counter-it-tracks-phases-out";
const LEAVES: &str = "a-real-effect-until-its-source-leaves-outlasts-its-phasing";
const COPY: &str = "a-real-copy-is-still-a-copy-when-it-has-phased-out-and-in";
const RING: &str = "a-real-ring-bearer-is-still-one-when-it-has-phased-out-and-in";
const SUSPECT: &str = "a-suspected-creature-is-still-suspected-when-it-has-phased-out-and-in";

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SourceSeesPhasedOut, "while-source-sees-phased-out"),
    (M::EndsAfterTheUntap, "phasing-ends-effects-late"),
    (M::EndsOneLink, "phasing-ends-one-link"),
    (M::PhasingEndsWhatStays, "phasing-ends-what-stays"),
    (M::PhasingEndsRingBearer, "phasing-ends-ring-bearer"),
];

/// Claim-scoped: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SourceSeesPhasedOut,
        &["702.26f"],
        &[TOOK, BOTH, UNTAP, TAPPED, COUNTER, BOTH_WAYS],
    ),
    (M::EndsAfterTheUntap, &["702.26f"], &[UNTAP, CHAIN]),
    (M::EndsOneLink, &["702.26f"], &[CHAIN]),
    (
        M::PhasingEndsWhatStays,
        &["702.26d"],
        &[COPY, SUSPECT, LEAVES],
    ),
    (M::PhasingEndsRingBearer, &["702.26d"], &[RING]),
    (M::UntilLeavesEndsToo, &["702.26d"], &[LEAVES]),
    (M::WhileHereGoesOn, &["702.26f"], &[TOOK, BOTH]),
];

/// The module each breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SourceSeesPhasedOut, "gx-view::ce::durations"),
    (M::EndsAfterTheUntap, "gx-core::act::lapse"),
    (M::EndsOneLink, "gx-core::act::lapse"),
    (M::PhasingEndsWhatStays, "gx-view::ce::durations"),
    (M::PhasingEndsRingBearer, "gx-core::control::step::ends"),
    (M::UntilLeavesEndsToo, "gx-front::lower::effects"),
    (M::WhileHereGoesOn, "gx-front::lower::effects"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::UntilLeavesEndsToo => Some("until-leaves-is-while-here"),
        M::WhileHereGoesOn => Some("while-here-is-until-leaves"),
        _ => None,
    }
}
