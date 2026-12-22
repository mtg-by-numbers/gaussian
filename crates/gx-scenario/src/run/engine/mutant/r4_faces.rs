//! `gx-scenario::run::engine::mutant::r4_faces`: engine points for face and
//! choice rules (CR 701.55b, 701.58b, 702.37e). A variant is a one-line wrong branch
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only. To add one: a variant, a `POINTS` row, a
//! `SCOPED` row, a `HOMES` row and the `on(..)` call site.

group! {
    R4Faces;
    /// A discard larger than the hand discards nothing, so a villainous
    /// choice of an impossible option does none of it (CR 701.55b).
    ImpossibleDiscardNothing,
    /// A cloaked permanent has no turn-face-up special action (CR 701.58b).
    CloakedNoSpecialTurnUp,
    /// A face-down morph permanent turns up for its mana cost, not its morph
    /// cost (CR 702.37e).
    MorphTurnsUpForManaCost,
    /// A morph cost's hybrid symbols are never announced or paid: the turn-up
    /// costs only its fixed symbols (CR 107.4e).
    MorphFlexDropped,
    /// Turning a face-down permanent with megamorph face up by paying its
    /// megamorph cost puts no +1/+1 counter on it (CR 702.37b).
    MegamorphNoCounter,
    /// Turning a cloaked megamorph permanent face up by paying its mana cost
    /// wrongly puts a +1/+1 counter on it (CR 702.37b, 701.58c).
    MegamorphManaWayAddsCounter,
    /// Casting a card face down with disguise uses the plain profile instead
    /// of the disguise profile, so it gets no ward {2} (CR 702.168b).
    DisguiseCastPlainProfile,
    /// A face-down permanent that became a copy turns up for its printed
    /// card's morph cost, not the copied one (CR 708.10).
    FaceDownCopyTurnsUpAsPrinted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ImpossibleDiscardNothing, "impossible-discard-does-nothing"),
    (M::CloakedNoSpecialTurnUp, "cloaked-not-special-turn-up"),
    (M::MorphTurnsUpForManaCost, "morph-turns-up-for-mana-cost"),
    (M::MorphFlexDropped, "morph-flex-dropped"),
    (M::MegamorphNoCounter, "megamorph-no-counter"),
    (
        M::MegamorphManaWayAddsCounter,
        "megamorph-mana-way-adds-counter",
    ),
    (M::DisguiseCastPlainProfile, "disguise-cast-plain-profile"),
    (
        M::FaceDownCopyTurnsUpAsPrinted,
        "face-down-copy-turns-up-as-printed",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ImpossibleDiscardNothing,
        &["701.55b"],
        &["a-villainous-choice-may-pick-an-impossible-option"],
    ),
    (
        M::ImpossibleDiscardNothing,
        &["609.3"],
        &["discarding-more-cards-than-the-hand-holds"],
    ),
    (
        M::CloakedNoSpecialTurnUp,
        &["701.58b"],
        &["a-cloaked-creature-turns-up-by-paying-its-cost"],
    ),
    (
        M::MorphTurnsUpForManaCost,
        &["702.37e"],
        &["a-face-down-morph-turns-up-by-paying-its-morph-cost"],
    ),
    (
        M::MorphFlexDropped,
        &["107.4e"],
        &["a-hybrid-symbol-in-a-morph-cost-is-announced-and-paid"],
    ),
    (
        M::MegamorphNoCounter,
        &["702.37b"],
        &[
            "a-real-megamorph-creature-turns-face-up-with-a-counter",
            "a-megamorph-creature-turned-face-up-by-effect-gets-no-counter",
        ],
    ),
    (
        M::MegamorphManaWayAddsCounter,
        &["702.37b"],
        &["a-megamorph-creature-turned-face-up-by-effect-gets-no-counter"],
    ),
    (
        M::DisguiseCastPlainProfile,
        &["702.168b"],
        &["a-disguised-creature-has-ward-two"],
    ),
    (
        M::FaceDownCopyTurnsUpAsPrinted,
        &["708.10"],
        &[
            "a-face-down-copy-turns-up-for-the-copied-morph-cost",
            "a-face-down-copy-of-a-megamorph-creature-turns-up-for-its-cost-with-a-counter",
            "a-face-down-creature-without-morph-copying-a-morph-creature-turns-up-for-that-cost",
            "a-face-down-morph-creature-copying-a-creature-without-morph-has-no-morph-turn-up",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ImpossibleDiscardNothing, "gx-core::exec::discard"),
    (M::CloakedNoSpecialTurnUp, "gx-core::control::special::turn_up_cost"),
    (M::MorphTurnsUpForManaCost, "gx-core::control::special::turn_up_cost"),
    (M::MorphFlexDropped, "gx-core::control::special::turn_up_cost"),
    (M::MegamorphNoCounter, "gx-core::control::special::is_megamorph"),
    (
        M::MegamorphManaWayAddsCounter,
        "gx-core::control::special::cost_ability",
    ),
    (M::DisguiseCastPlainProfile, "gx-core::control::cast::propose"),
    (
        M::FaceDownCopyTurnsUpAsPrinted,
        "gx-core::control::special::turn_up_card",
    ),
];
