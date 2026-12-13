// group: EngEntryCopy + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_entry_copy`: the engine points for a permanent that
//! enters as a copy of another (CR 614.1c, 614.12, 707.2, 707.5, 707.6, 603.6a). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngEntryCopy;
    /// The copy's record is written by a batch of its own after the entering batch, so what
    /// watches the entry sees the printed card: the copied card's "enters" trigger never fires
    /// (CR 603.6a, 614.12).
    LateCopyRecord,
    /// The copy also takes the size the copied permanent has now above its printed one, as the
    /// size effect on it this turn and its counters are copiable values (wrong, CR 707.2).
    PumpedCopy,
    /// The copy enters as the printed card does, with the printed entry and not the copied
    /// card's: the counters the copied card enters with are not put on it (wrong, CR 614.12, 707.6).
    PrintedEntryKept,
    /// The copied card's own "may enter as a copy" is dropped, so a copy of a permanent that
    /// copied nothing is not asked again (wrong, CR 707.5, 614.5).
    CopyAsksOnce,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LateCopyRecord, "entry-copy-after-the-triggers"),
    (M::PumpedCopy, "entry-copy-takes-the-pump"),
    (M::PrintedEntryKept, "entry-copy-keeps-printed-entry"),
    (M::CopyAsksOnce, "entry-copy-asks-once"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const ASKED_AGAIN: &str = "a-copy-of-a-permanent-that-copied-nothing-is-asked-again";
const COPIED: &str = "a-permanent-that-enters-as-a-copy-has-the-entry-and-trigger-of-the-copied-card";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::LateCopyRecord, &["614.12"], &[COPIED]),
    (M::PumpedCopy, &["707.5"], &[COPIED]),
    (M::PrintedEntryKept, &["614.12"], &[COPIED]),
    (M::CopyAsksOnce, &["707.5"], &[ASKED_AGAIN]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LateCopyRecord, "gx-core::act::entering::copying"),
    (M::PumpedCopy, "gx-core::act::entering::copying"),
    (M::PrintedEntryKept, "gx-core::act::entering::copying"),
    (M::CopyAsksOnce, "gx-core::act::entering::copying"),
];
