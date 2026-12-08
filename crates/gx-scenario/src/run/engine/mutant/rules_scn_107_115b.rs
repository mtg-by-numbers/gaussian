//! `gx-scenario::run::engine::mutant::rules_scn_107_115b`: engine points for
//! the CR 107 to 115 rules slice (undetermined number is 0, snow mana symbol,
//! permanent losing all permanent types, zero-target optional spell, modal
//! spell retargeting keeping mode, a copy's new targets). Each variant is a one-line wrong branch
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    RulesScn107b;
    /// Counting counters on a gone object with no held last-known row yields 1
    /// instead of 0 (CR 107.2 broken).
    UndeterminedCountIsOne,
    /// Any mana in the pool pays a `{S}` snow mana symbol, even from a
    /// non-snow source (CR 107.4h broken).
    AnyManaPaysSnow,
    /// A permanent on the battlefield that loses all of its permanent types is
    /// put into its owner's graveyard as a state-based action (CR 110.4c broken).
    TypelessPermanentLeaves,
    /// An "up to" target slot with no legal candidate makes the spell
    /// uncastable instead of allowing zero targets (CR 115.6 broken).
    ZeroTargetsNotAllowed,
    /// Choosing new targets for a copy of a modal spell jumps back to mode
    /// announcement instead of keeping the copied mode (CR 115.8 broken).
    NewTargetsAsksMode,
    /// A copy's controller is never asked for new targets: the copy keeps the
    /// copied ones with no choice posed (CR 115.7d broken).
    NewTargetsSkipped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::UndeterminedCountIsOne, "undetermined-count-is-one"),
    (M::AnyManaPaysSnow, "any-mana-pays-snow"),
    (M::TypelessPermanentLeaves, "typeless-permanent-leaves"),
    (M::ZeroTargetsNotAllowed, "zero-targets-not-allowed"),
    (M::NewTargetsAsksMode, "new-targets-asks-mode"),
    (M::NewTargetsSkipped, "new-targets-skipped"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UndeterminedCountIsOne,
        &["107.2"],
        &["a-number-that-cannot-be-determined-is-zero"],
    ),
    (
        M::AnyManaPaysSnow,
        &["107.4h"],
        &["a-snow-symbol-needs-mana-from-a-snow-source"],
    ),
    (
        M::TypelessPermanentLeaves,
        &["110.4c"],
        &["a-permanent-that-loses-all-permanent-types-stays-a-permanent"],
    ),
    (
        M::ZeroTargetsNotAllowed,
        &["115.6"],
        &["a-spell-allowing-zero-targets-is-targeted-only-when-one-is-chosen"],
    ),
    (
        M::NewTargetsAsksMode,
        &["115.8"],
        &["a-modal-spell-targets-only-its-chosen-mode-and-retargeting-keeps-it"],
    ),
    (
        M::NewTargetsSkipped,
        &["115.7d"],
        &["choosing-new-targets-for-a-copy-may-keep-the-original-target"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UndeterminedCountIsOne, "gx-core::exec"),
    (M::AnyManaPaysSnow, "gx-core::mana"),
    (M::TypelessPermanentLeaves, "gx-view::sba_cand"),
    (M::ZeroTargetsNotAllowed, "gx-core::control::cast::candidates"),
    (M::NewTargetsAsksMode, "gx-core::control::cast::resolving"),
    (M::NewTargetsSkipped, "gx-core::control::cast::resolving"),
];
