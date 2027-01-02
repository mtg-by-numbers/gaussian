//! `gx-scenario::run::engine::mutant::eng_enter_if`: engine points for a
//! permanent's conditional entry counters ("if it was kicked, it enters with
//! two +1/+1 counters", "raid: it enters with a +1/+1 counter if you attacked
//! this turn"; CR 614.1c, 702.33d). A variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only. To add one: a variant, a
//! `POINTS` row, a `SCOPED` row, a `HOMES` row and the `on(..)` call site.

group! {
    EngEnterIf;
    /// `apply_own` adds a conditional counter pair without testing its
    /// condition (CR 614.1c, 702.33d).
    EnterPair1IfIgnored,
    /// `counted_amount` counts the objects where the entry reads the
    /// greatest power among them (CR 614.1c, 208.1).
    EnterCountedMaxIsCount,
    /// The second count of an entry with two is not added (wrong, CR 122.6).
    EnterSecondCountDropped,
    /// An entry with "two counters for each" puts one for each (wrong, CR 122.6).
    EnterCountedTimesDropped,
    /// A bloodthirst X entry reads the most damage one opponent took, not the
    /// total over the opponents (wrong, CR 702.54b).
    BloodthirstXTakesOne,
    /// The amount of a counted entry reads "you" as the controller of the
    /// card before it moves (wrong, CR 109.5, 614.12).
    CountedEntryReadsSlotController,
    /// A permanent an effect puts onto the battlefield under a player's
    /// control has its entry counters put by its owner (wrong, CR 122.6a).
    EntrySeatNotNamed,
    /// An entry that reads "for each creature that convoked it" counts every
    /// tapped permanent its controller has (wrong, CR 702.51c).
    ConvokedReadsEveryTapped,
    /// `convoked_by` matches every tapped permanent instead of reading the
    /// source's `CONVOKED` rows (wrong, CR 702.51c).
    ConvokedSetMatchesEveryTapped,
    /// `carry_convoked` skips copying the spell's `CONVOKED` rows onto the
    /// permanent it becomes on entry (wrong, CR 702.51c, 400.7).
    ConvokedNotCarriedOnEntry,
    /// `convoked_by` compares only the 12-bit slot of a `CONVOKED` tag,
    /// ignoring incarnation so a blinked creature still matches (wrong, CR 400.7, 702.51c).
    ConvokedMatchesSlotOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EnterPair1IfIgnored, "enter-pair1-if-ignored"),
    (M::EnterCountedMaxIsCount, "enter-counted-max-is-count"),
    (M::EnterSecondCountDropped, "enter-second-count-dropped"),
    (M::EnterCountedTimesDropped, "enter-counted-times-dropped"),
    (M::BloodthirstXTakesOne, "bloodthirst-x-takes-one"),
    (M::CountedEntryReadsSlotController, "counted-entry-reads-slot-controller"),
    (M::EntrySeatNotNamed, "entry-seat-not-named"),
    (M::ConvokedReadsEveryTapped, "convoked-reads-every-tapped"),
    (M::ConvokedSetMatchesEveryTapped, "convoked-set-matches-every-tapped"),
    (M::ConvokedNotCarriedOnEntry, "convoked-not-carried-on-entry"),
    (M::ConvokedMatchesSlotOnly, "convoked-matches-slot-only"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EnterPair1IfIgnored,
    &["614.1c", "702.33d", "702.54a"],
    &[
        "if-kicked-a-real-creature-enters-with-counters",
        "a-real-bloodthirst-creature-enters-with-counters-after-an-opponent-is-damaged",
        "a-bloodthirst-creature-ignores-damage-to-its-own-controller",
        "raid-a-real-creature-enters-with-a-counter-after-an-attack",
        "a-real-kicked-creature-counts-the-nonbasic-lands-of-every-opponent",
    ],
), (
    M::EnterCountedMaxIsCount,
    &["614.1c"],
    &["a-real-creature-enters-with-counters-equal-to-the-greatest-power-among-yours"],
), (
    M::EnterSecondCountDropped,
    &["122.6", "702.33d"],
    &[
        "a-real-creature-enters-with-counters-from-two-counts",
        "a-real-kicked-creature-counts-the-nonbasic-lands-of-every-opponent",
    ],
), (
    M::EnterCountedTimesDropped,
    &["614.1c"],
    &["a-real-creature-enters-with-two-counters-for-each-other-nontoken-human"],
), (
    M::BloodthirstXTakesOne,
    &["702.54b"],
    &["a-real-bloodthirst-x-creature-enters-with-the-total-damage-to-the-opponents"],
), (
    M::CountedEntryReadsSlotController,
    &["702.54b"],
    &[
        "a-real-bloodthirst-x-creature-put-under-another-players-control-counts-that-players-opponents",
        "a-real-bloodthirst-x-creature-put-under-another-players-control-ignores-that-players-own-damage",
        "a-real-bloodthirst-x-creature-put-under-another-players-control-adds-up-all-its-opponents",
    ],
), (
    M::CountedEntryReadsSlotController,
    &["614.1c"],
    &["a-real-counted-entry-under-another-players-control-counts-that-players-creatures"],
), (
    M::EntrySeatNotNamed,
    &["122.6a"],
    &[
        "a-real-entry-s-counters-are-put-by-the-player-an-effect-gives-it-to",
        "a-real-entry-s-counters-are-not-put-by-the-owner-an-effect-took-it-from",
    ],
), (
    M::ConvokedReadsEveryTapped,
    &["702.51c"],
    &["a-real-creature-enters-with-counters-for-each-creature-that-convoked-it"],
), (
    M::ConvokedSetMatchesEveryTapped,
    &["702.51c"],
    &[
        "a-real-creature-puts-counters-on-each-creature-that-convoked-it",
        "a-real-creature-gives-flying-counters-to-creatures-that-convoked-it",
    ],
), (
    M::ConvokedNotCarriedOnEntry,
    &["702.51c"],
    &[
        "a-real-creature-puts-counters-on-each-creature-that-convoked-it",
        "a-real-creature-gives-flying-counters-to-creatures-that-convoked-it",
    ],
), (
    M::ConvokedMatchesSlotOnly,
    &["400.7", "702.51c"],
    &["a-real-creature-gives-flying-counters-to-creatures-that-convoked-it"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EnterPair1IfIgnored, "gx-core::act::entering::own::apply_own"),
    (M::EnterCountedMaxIsCount, "gx-core::act::entering::counted_amount"),
    (M::EnterSecondCountDropped, "gx-core::act::entering::own::collect_own_counters"),
    (M::EnterCountedTimesDropped, "gx-core::act::entering::counted_amount"),
    (M::BloodthirstXTakesOne, "gx-core::act::entering::spell_fact::opponents"),
    (M::CountedEntryReadsSlotController, "gx-core::act::entering::own::counted_ctl"),
    (M::EntrySeatNotNamed, "gx-core::act::entering::own::entry_seat"),
    (M::ConvokedReadsEveryTapped, "gx-core::act::entering::spell_fact::tapped_of"),
    (M::ConvokedSetMatchesEveryTapped, "gx-core::control::cast::convoke::assign::convoked_by"),
    (M::ConvokedNotCarriedOnEntry, "gx-core::control::cast::cost_link::carry_convoked"),
    (M::ConvokedMatchesSlotOnly, "gx-core::control::cast::convoke::assign::convoked_by"),
];
