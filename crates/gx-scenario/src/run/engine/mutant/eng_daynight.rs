// group: EngDayNight + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_daynight`: engine points for day and
//! night (CR 732; `docs/rules/731-732-merge-day-night.md`). A variant is a
//! one-line wrong branch in the engine behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngDayNight;
    /// Day becoming night leaves it day (CR 732.1a).
    NightWrittenAsDay,
    /// One spell last turn is taken for none, so day turns to night (CR 732.2a).
    DayTurnsAtOneSpell,
    /// The check forgets the previous turn's spells, so night never turns to day (CR 732.2b).
    NightIgnoresPreviousTurn,
    /// A game that is neither day nor night is checked as day (CR 732.1, 732.2c).
    NeitherTurnsNight,
    /// A daybound card entering at night enters on its front face (CR 702.145b).
    DayboundEntersFrontAtNight,
    /// The first daybound permanent leaves the game neither day nor night (CR 702.145d).
    FirstDayboundLeavesNeither,
    /// Any transform effect turns a daybound or nightbound permanent (CR 702.145b, 702.145e).
    DayboundTransformsFreely,
    /// A daybound permanent keeps its front face as night falls (CR 702.145c).
    DayboundStaysFrontAtNight,
    /// A nightbound permanent keeps its back face as day comes (CR 702.145f).
    NightboundStaysBackAtDay,
    /// A permanent that lost all abilities, or copies another card, is read by its printed face (CR 702.145b, 702.145f, 613.1f, 707.2).
    BoundReadsPrintedFace,
    /// A daybound permanent already on the battlefield leaves the game neither (CR 702.145d).
    NeitherScanSkipped,
    /// Nightbound alone makes it day, not night (CR 702.145g).
    NightboundAloneMakesDay,
    /// The first day or night is heard as day becoming night or the reverse (CR 732.1, 603.2).
    DayNightHearsTheFirst,
    /// The check turns a daybound permanent with its back face up and a nightbound one with its front face up, not the reverse (CR 702.145c, 702.145f).
    BoundTurnsTheWrongFace,
    /// A daybound card at night takes its back face only after its front face's entry and the grants that match it (CR 616.1d).
    DayboundTurnsAfterEntry,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NightWrittenAsDay, "night-written-as-day"),
    (M::DayTurnsAtOneSpell, "day-turns-at-one-spell"),
    (M::NightIgnoresPreviousTurn, "night-ignores-previous-turn"),
    (M::NeitherTurnsNight, "neither-turns-night"),
    (M::DayboundEntersFrontAtNight, "daybound-enters-front-at-night"),
    (M::FirstDayboundLeavesNeither, "first-daybound-leaves-neither"),
    (M::DayboundTransformsFreely, "daybound-transforms-freely"),
    (M::DayboundStaysFrontAtNight, "daybound-stays-front-at-night"),
    (M::NightboundStaysBackAtDay, "nightbound-stays-back-at-day"),
    (M::BoundReadsPrintedFace, "bound-reads-printed-face"),
    (M::NeitherScanSkipped, "neither-scan-skipped"),
    (M::NightboundAloneMakesDay, "nightbound-alone-makes-day"),
    (M::DayNightHearsTheFirst, "day-night-hears-the-first"),
    (M::BoundTurnsTheWrongFace, "bound-turns-the-wrong-face"),
    (M::DayboundTurnsAfterEntry, "daybound-turns-after-entry"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NightWrittenAsDay,
        &["732.1a"],
        &["day-becomes-night-when-the-previous-active-seat-cast-no-spell"],
    ),
    (
        M::DayTurnsAtOneSpell,
        &["732.2a"],
        &["day-stays-day-when-the-previous-active-seat-cast-one-spell"],
    ),
    (
        M::NightIgnoresPreviousTurn,
        &["732.2", "732.2b"],
        &["night-becomes-day-when-the-previous-active-seat-cast-two-spells"],
    ),
    (
        M::NightIgnoresPreviousTurn,
        &["732.2"],
        &["night-becomes-day-when-the-previous-active-seat-cast-two-spells"],
    ),
    (
        M::NightIgnoresPreviousTurn,
        &["732.2b"],
        &["night-becomes-day-when-the-previous-active-seat-cast-two-spells"],
    ),
    (
        M::NeitherTurnsNight,
        &["732.1"],
        &["neither-day-nor-night-is-left-alone-by-the-untap-step"],
    ),
    (
        M::NeitherTurnsNight,
        &["732.2c"],
        &["neither-day-nor-night-is-left-alone-by-the-untap-step"],
    ),
    (
        M::DayboundEntersFrontAtNight,
        &["702.145b"],
        &["a-real-daybound-card-cast-at-night-enters-transformed"],
    ),
    (
        M::FirstDayboundLeavesNeither,
        &["702.145d"],
        &["a-real-daybound-card-entering-a-game-with-neither-makes-it-day"],
    ),
    (
        M::DayboundTransformsFreely,
        &["702.145b"],
        &["a-transform-effect-leaves-a-daybound-permanent-alone"],
    ),
    (
        M::DayboundTransformsFreely,
        &["702.145e"],
        &["a-transform-effect-leaves-a-nightbound-permanent-alone"],
    ),
    (
        M::DayboundStaysFrontAtNight,
        &["702.145c"],
        &["a-real-daybound-permanent-transforms-as-night-falls"],
    ),
    (
        M::DayboundStaysFrontAtNight,
        &["702.145a"],
        &["a-real-daybound-permanent-transforms-as-night-falls"],
    ),
    (
        M::NightboundStaysBackAtDay,
        &["702.145f"],
        &["a-real-nightbound-permanent-transforms-as-day-comes"],
    ),
    (
        M::BoundReadsPrintedFace,
        &["702.145c"],
        &["a-real-daybound-permanent-that-lost-its-abilities-is-not-turned-at-night"],
    ),
    (
        M::NeitherScanSkipped,
        &["702.145d"],
        &["a-real-copy-of-a-daybound-permanent-makes-it-day"],
    ),
    (
        M::NightboundAloneMakesDay,
        &["702.145g"],
        &["a-real-copy-of-a-nightbound-permanent-makes-it-night"],
    ),
    (
        M::DayNightHearsTheFirst,
        &["732.1"],
        &["a-real-creature-entering-a-game-with-neither-hears-no-change"],
    ),
    (
        M::BoundTurnsTheWrongFace,
        &["702.145c"],
        &["a-copy-of-a-daybound-permanent-is-not-turned-back-and-forth-at-night"],
    ),
    (
        M::BoundTurnsTheWrongFace,
        &["702.145f"],
        &["a-copy-of-a-nightbound-permanent-is-not-turned-back-and-forth-at-day"],
    ),
    (
        M::DayboundTurnsAfterEntry,
        &["616.1d"],
        &["daybound-enters-transformed-before-counter-replacements"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NightWrittenAsDay, "gx-state::event::emit::faces"),
    (M::DayTurnsAtOneSpell, "gx-core::control::daynight"),
    (M::NightIgnoresPreviousTurn, "gx-core::control::daynight"),
    (M::NeitherTurnsNight, "gx-core::control::daynight"),
    (M::DayboundEntersFrontAtNight, "gx-core::act::entering::bound"),
    (M::FirstDayboundLeavesNeither, "gx-core::act::entering::bound"),
    (M::DayboundTransformsFreely, "gx-core::control::daynight"),
    (M::DayboundStaysFrontAtNight, "gx-core::control::daynight"),
    (M::NightboundStaysBackAtDay, "gx-core::control::daynight"),
    (M::BoundReadsPrintedFace, "gx-core::control::daynight"),
    (M::NeitherScanSkipped, "gx-core::control::daynight"),
    (M::NightboundAloneMakesDay, "gx-core::control::daynight"),
    (M::DayNightHearsTheFirst, "gx-core::trigger::program"),
    (M::BoundTurnsTheWrongFace, "gx-core::control::daynight"),
    (M::DayboundTurnsAfterEntry, "gx-core::act::entering::bound"),
];
