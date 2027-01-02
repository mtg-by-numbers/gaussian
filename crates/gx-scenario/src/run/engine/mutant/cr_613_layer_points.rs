// group: Cr613LayerPoints + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_613_layer_points`: engine points for
//! the layer rules of CR 613 that only a store-rewriting or card-rewriting
//! wrong engine used to prove (#6230). Each variant turns on one
//! `gx_state::mutant` point, a one-line wrong branch in `gx-view` where the
//! rule is carried out: the layer a part is walked in, the walk-order key, the
//! layer-1a pass, the face-down profile, a static's timestamp, the parts of an
//! effect, a layer-7 change, and the dependency order. Several replace a
//! fixture of the same name that rewrote the card table or the store.
//! Compiled in a debug build only.

group! {
    Cr613LayerPoints;
    /// A layer-4 type change is walked after the power and toughness
    /// sublayers, so a count of types made in layer 4 misses it (CR 613.1d).
    TypesChangeAfterSize,
    /// A layer-7 change of power and toughness loses its toughness half
    /// (CR 613.1g).
    PumpToughnessDropped,
    /// The copy effects of sublayer 1a apply newest first, so the oldest copy
    /// wins among several (CR 613.2a).
    CopyLatestFirst,
    /// Layer 1b leaves a face-down permanent its card's name (CR 613.2b).
    FaceDownKeepsName,
    /// A face-down permanent's copiable values are the card under its profile,
    /// not what layer 1 made it (CR 613.2c).
    CopyReadsLayer0,
    /// A static given to more objects than the walk holds one by one works on the first alone
    /// (CR 113.10a).
    FoldedGrantFirstObjectOnly,
    /// Such a static is lost by every object when one of them loses its abilities (CR 113.10b).
    FoldedGrantLostByAll,
    /// A characteristic-defining ability is an ordinary effect: it waits its
    /// turn by timestamp (CR 613.3).
    CdaNotFirst,
    /// An effect that sets power and toughness, a defining one too, applies
    /// after the switching sublayer, so a pump has already changed what it
    /// sets (CR 613.4, 613.4b).
    SetPtLate,
    /// An effect that switches power and toughness applies before the
    /// sublayers that set and modify them (CR 613.4d).
    SwitchEarly,
    /// An effect of several parts applies its first part alone (CR 613.6).
    FirstPartOnly,
    /// Within a layer the newest effect applies first (CR 613.7).
    NewestEffectFirst,
    /// A static ability's effect is older than every other effect, not as old
    /// as its object (CR 613.7a).
    StaticStampedOldest,
    /// A layer-7 filter on power or toughness makes no dependency, so layer 7
    /// keeps timestamp order (CR 613.8, 613.8a).
    PtDependencyIgnored,
    /// The effects of a dependency loop apply newest first (CR 613.8b).
    LoopNewestFirst,
    /// A rules effect is swept with the control effects, before layer 4 has
    /// changed what its objects are and before layer 7 has set their final
    /// power and toughness, not after every other effect (CR 613.11).
    RulesAppliedEarly,
    /// A check of base power or toughness reads the printed size, not the one an
    /// effect set it to (CR 208.4b, 613.4b).
    BaseSizePrinted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TypesChangeAfterSize, "types-change-after-size"),
    (M::PumpToughnessDropped, "pump-toughness-dropped"),
    (M::CopyLatestFirst, "copy-latest-first"),
    (M::FaceDownKeepsName, "face-down-keeps-name"),
    (M::CopyReadsLayer0, "copy-reads-layer0"),
    (M::CdaNotFirst, "cda-not-first"),
    (M::SetPtLate, "set-pt-late"),
    (M::SwitchEarly, "switch-early"),
    (M::FirstPartOnly, "first-part-only"),
    (M::NewestEffectFirst, "newest-effect-first"),
    (M::StaticStampedOldest, "static-stamped-oldest"),
    (M::PtDependencyIgnored, "pt-dependency-ignored"),
    (M::LoopNewestFirst, "loop-newest-first"),
    (M::RulesAppliedEarly, "rules-applied-early"),
    (M::BaseSizePrinted, "base-size-printed"),
    (M::FoldedGrantFirstObjectOnly, "folded-grant-first-object-only"),
    (M::FoldedGrantLostByAll, "folded-grant-lost-by-all"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it (the rows of the fixtures they replace).
pub const ALL: &[(M, &[&str])] = &[
    (M::PumpToughnessDropped, &["613.1g"]),
    (M::CdaNotFirst, &["613.3"]),
    (
        M::SetPtLate,
        &["613.4", "613.4a", "613.4b", "208.2", "208.2a", "208.4", "208.4a", "604.3"],
    ),
    (M::SwitchEarly, &["613.4d"]),
    (M::RulesAppliedEarly, &["613.11", "613.9"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TypesChangeAfterSize,
        &["613.1d"],
        &["a-count-condition-reads-types-the-layers-made"],
    ),
    (
        M::CopyLatestFirst,
        &["613.2a"],
        &["copy-effects-apply-in-timestamp-order-before-face-down"],
    ),
    (
        M::FaceDownKeepsName,
        &["613.2b"],
        &["a-face-down-permanent-has-no-name"],
    ),
    (
        M::CopyReadsLayer0,
        &["613.2c"],
        &["a-copy-takes-the-face-down-profile"],
    ),
    (
        M::FirstPartOnly,
        &["613.6"],
        &["one-effect-applies-each-part-in-its-own-layer"],
    ),
    (
        M::NewestEffectFirst,
        &["613.7"],
        &["a-later-static-overrides-an-earlier-one"],
    ),
    (
        M::StaticStampedOldest,
        &["613.7a"],
        &["a-static-and-an-effect-order-by-timestamp"],
    ),
    (
        M::PtDependencyIgnored,
        &["613.8a", "613.8"],
        &["an-older-power-threshold-effect-waits-for-the-newer-pump"],
    ),
    (
        M::PtDependencyIgnored,
        &["613.8"],
        &["an-older-power-threshold-effect-waits-for-the-newer-pump"],
    ),
    (
        M::LoopNewestFirst,
        &["613.8b"],
        &[
            "a-type-loop-falls-back-to-timestamp-order",
            "two-real-takers-in-a-loop-go-by-age-the-ooze-first",
            "two-real-takers-in-a-loop-go-by-age-the-mimic-first",
        ],
    ),
    (
        M::BaseSizePrinted,
        &["208.4b"],
        &["a-base-power-check-sees-a-set-base-power"],
    ),
    (
        M::FoldedGrantFirstObjectOnly,
        &["613.1f"],
        &[
            "a-real-static-given-to-seventy-artifacts-works-on-each",
            "three-givers-of-one-static-to-thirty-creatures-each-count-and-one-leaves",
        ],
    ),
    (
        M::FoldedGrantLostByAll,
        &["613.1f"],
        &["one-of-seventy-creatures-with-a-given-static-loses-its-abilities-and-the-rest-keep-theirs"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TypesChangeAfterSize, "gx-view::ce"),
    (M::PumpToughnessDropped, "gx-view::chars"),
    (M::CopyLatestFirst, "gx-view::chars"),
    (M::FaceDownKeepsName, "gx-view::chars::copy"),
    (M::CopyReadsLayer0, "gx-view::chars::copy"),
    (M::CdaNotFirst, "gx-view::ce"),
    (M::SetPtLate, "gx-view::ce"),
    (M::SwitchEarly, "gx-view::ce"),
    (M::FirstPartOnly, "gx-view::ce"),
    (M::NewestEffectFirst, "gx-view::ce"),
    (M::StaticStampedOldest, "gx-view::ce"),
    (M::PtDependencyIgnored, "gx-view::chars"),
    (M::LoopNewestFirst, "gx-view::chars"),
    (M::RulesAppliedEarly, "gx-view::ce"),
    (M::BaseSizePrinted, "gx-core::exec::query"),
    (M::FoldedGrantFirstObjectOnly, "gx-view::chars"),
    (M::FoldedGrantLostByAll, "gx-view::chars"),
];
