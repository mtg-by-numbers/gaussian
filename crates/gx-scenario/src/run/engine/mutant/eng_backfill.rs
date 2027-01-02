//! `gx-scenario::run::engine::mutant::eng_backfill`: engine points for the
//! hand-checked breaks of #2188 (CR 506.4d) and #2194 (CR 601.2b, 601.2c,
//! 608.2b, 608.2h): the combat-role rows of a blocking planeswalker or
//! battle, the X list of a spell with a target, and the computed reads of a
//! target filter, and the one-type mana alternative of a source that adds two
//! mana of any one colour (CR 605.3a), and riot's choice and haste (CR
//! 702.136a), and the stamp of a resolution's effect on a permanent it put
//! onto the battlefield (CR 613.7n), and the commander mana value a pump reads
//! in a hidden zone (CR 903.3e), and a spell's "can't be countered" on the stack
//! (CR 113.6g). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on
//! for each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled
//! in a debug build only. To add one: a variant, a `POINTS` row, a `SCOPED`
//! row, a `HOMES` row and the `on(..)` call site.

group! {
    EngBackfill;
    /// `leaves_as` drops an attacked row whose object also blocks, though it
    /// is still a blocking creature (CR 506.4d).
    AttackedBlockerLeavesCombat,
    /// `is` takes the attacked row of a blocking object for no blocker row
    /// (CR 506.4d).
    BlockerRoleRejectsAttackedRow,
    /// `announce_list` lists every X the seat can pay, not only the X that
    /// leaves each target spec a legal candidate (CR 601.2b, 601.2c).
    AnnounceXUnfiltered,
    /// `fill_frame` leaves the filter's register operands unread at a
    /// `Choose` frame, so every register is dead (CR 608.2h).
    FillFrameSkipsRegisters,
    /// `source_prop` reads the source's characteristic without last known
    /// information once the source has left (CR 608.2b).
    PropOfDropsLki,
    /// The total over an event group counts a member that has left as 0, not
    /// as it last existed (CR 603.10a, 608.2h).
    GroupSumDropsDeparted,
    /// A target filter reads its count operand as 0 (CR 608.2b).
    CountOperandReadsZero,
    /// A target filter reads the controller's this-turn tally operand as 0
    /// (CR 608.2h, 500.4).
    TallyOperandReadsZero,
    /// A filter's source-counter operand reads as 0 (CR 608.2h, 122.1, 603.2,
    /// 601.3).
    CounterOperandReadsZero,
    /// A commander's return option is never recorded as offered when the card
    /// goes to the graveyard or exile, so a destroyed commander offers nothing
    /// (CR 903.9a).
    CommanderReturnNotRecorded,
    /// The hone effect reads its counter count as 1 whatever the permanent
    /// carries (CR 122.1j).
    HoneCountForcedToOne,
    /// The planeswalker's share of a trample-over-planeswalkers attacker's
    /// damage past its blockers is always its loyalty, whatever the seat
    /// chose (CR 702.19c).
    TrampleWalkerShareIgnoresChoice,
    /// A read-ahead Saga's number is asked after the replacements of its
    /// entering counters ran, so a doubler modifies a placeholder of one and
    /// the answer adds the rest: 2 + 2, not twice 3 (CR 702.155b, 614.12).
    ReadAheadAskedAfterReplacements,
    /// A source with more than four alternatives of two units of one type
    /// each counts its first ability's yield alone, not two units of any one
    /// of those types (CR 605.3a, 601.2g).
    OneTypeArmUnread,
    /// Riot's haste mark carries no layer-6 entry, so a riot creature whose
    /// controller chose haste has none (CR 702.136a).
    RiotHasteIgnored,
    /// Choosing haste for riot keeps the additional +1/+1 counter as well
    /// (CR 702.136a).
    RiotHasteKeepsCounter,
    /// Riot's choice is asked after the replacements of its entering counters
    /// ran, so a doubler doubles the placeholder counter and choosing haste
    /// takes only one of the two away (CR 702.136a, 614.12).
    RiotAskedAfterReplacements,
    /// A resolution's continuous effect takes a stamp older than the object
    /// that entered just before it in the same resolution, so the object's
    /// own static is applied after it (CR 613.7n).
    PutEffectStampedFirst,
    /// The greatest mana value among a seat's commanders skips a commander in
    /// its owner's hand or library, though "your commander" is found in every
    /// zone (CR 903.3e).
    CommanderMvHiddenZonesUnread,
    /// A spell's "can't be countered" ability is not read on the stack, so
    /// a counter effect counters it (CR 113.6g, 101.2).
    CantBeCounteredIgnored,
    /// A spell's "can't be copied" ability is not read on the stack, so an effect copies it (CR 101.2, 707.10).
    CantBeCopiedIgnored,
    /// The engine reads no hybrid or Phyrexian symbols from the card table, so a spell
    /// costing only a hybrid symbol costs nothing and is listed with no mana
    /// (CR 107.4e, 601.2f-h).
    RealFlexPipsUnread,
    /// A spell's hybrid or Phyrexian symbol is announced with every option,
    /// payable or not (CR 107.4e, 601.2b, 601.2h).
    CastFlexOptionUnfiltered,
    /// A source whose abilities add mana under two restriction classes counts
    /// one unit per class, though its one `{T}` makes only one (CR 605.3a,
    /// 106.6).
    OneTapCountsEachClass,
    /// An attacked planeswalker or battle that stops being a creature goes on
    /// blocking (CR 506.4d).
    AttackedBlockerKeepsBlocking,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttackedBlockerLeavesCombat, "attacked-blocker-leaves-combat"),
    (
        M::AttackedBlockerKeepsBlocking,
        "attacked-blocker-keeps-blocking",
    ),
    (M::BlockerRoleRejectsAttackedRow, "blocker-role-rejects-attacked-row"),
    (M::AnnounceXUnfiltered, "announce-x-unfiltered"),
    (M::FillFrameSkipsRegisters, "fill-frame-skips-registers"),
    (M::PropOfDropsLki, "prop-of-drops-lki"),
    (M::GroupSumDropsDeparted, "group-sum-drops-departed"),
    (M::CountOperandReadsZero, "count-operand-reads-zero"),
    (M::TallyOperandReadsZero, "tally-operand-reads-zero"),
    (M::CounterOperandReadsZero, "counter-operand-reads-zero"),
    (M::CommanderReturnNotRecorded, "commander-return-not-recorded"),
    (M::HoneCountForcedToOne, "hone-count-forced-to-one"),
    (M::TrampleWalkerShareIgnoresChoice, "trample-walker-share-ignores-choice"),
    (M::ReadAheadAskedAfterReplacements, "read-ahead-asked-after-replacements"),
    (M::OneTypeArmUnread, "one-type-arm-unread"),
    (M::RiotHasteIgnored, "riot-haste-ignored"),
    (M::RiotHasteKeepsCounter, "riot-haste-keeps-counter"),
    (M::RiotAskedAfterReplacements, "riot-asked-after-replacements"),
    (M::PutEffectStampedFirst, "put-effect-stamped-first"),
    (M::CommanderMvHiddenZonesUnread, "commander-mv-hidden-zones-unread"),
    (M::CantBeCounteredIgnored, "cant-be-countered-ignored"),
    (M::CantBeCopiedIgnored, "cant-be-copied-ignored"),
    (M::RealFlexPipsUnread, "real-flex-pips-unread"),
    (M::CastFlexOptionUnfiltered, "cast-flex-option-unfiltered"),
    (M::OneTapCountsEachClass, "one-tap-counts-each-class"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttackedBlockerLeavesCombat,
        &["506.4d"],
        &["a-creature-planeswalker-blocker-stays-a-blocker-when-it-stops-being-attacked"],
    ),
    (
        M::BlockerRoleRejectsAttackedRow,
        &["506.4d"],
        &["a-creature-planeswalker-blocker-stays-a-blocker-when-it-stops-being-attacked"],
    ),
    (
        M::AnnounceXUnfiltered,
        &["601.2b", "601.2c"],
        &["an-x-target-spell-offers-only-x-with-a-target"],
    ),
    (
        M::FillFrameSkipsRegisters,
        &["608.2h"],
        &[
            "a-search-reads-a-count-once",
            "a-real-combat-damage-trigger-puts-a-card-by-the-damage-dealt",
        ],
    ),
    (
        M::PropOfDropsLki,
        &["608.2b"],
        &["a-target-filter-reads-the-departed-source"],
    ),
    (
        M::GroupSumDropsDeparted,
        &["608.2h"],
        &["a-real-death-trigger-targets-by-the-mana-value-the-dead-creature-had"],
    ),
    (
        M::CountOperandReadsZero,
        &["608.2b"],
        &["a-target-filter-reads-a-count-now"],
    ),
    (
        M::CountOperandReadsZero,
        &["508.1c"],
        &["a-real-gate-reads-the-hand-as-attackers-are-declared"],
    ),
    (
        M::TallyOperandReadsZero,
        &["608.2h"],
        &["a-real-end-step-trigger-targets-by-the-life-its-controller-gained"],
    ),
    (
        M::TallyOperandReadsZero,
        &["508.6"],
        &["a-real-creature-returns-a-card-no-dearer-than-the-players-attacked-this-combat"],
    ),
    (
        M::CounterOperandReadsZero,
        &["608.2h", "122.6"],
        &[
            "a-real-cast-trigger-compares-mana-value-with-counters-on-its-source",
            "a-real-graveyard-permission-compares-mana-value-with-counters-on-its-source",
        ],
    ),
    (
        M::CommanderReturnNotRecorded,
        &["903.9a"],
        &[
            "an-op-that-destroys-a-commander-offers-the-return-at-once",
            "commander-redeclined-return-is-offered-again",
        ],
    ),
    (
        M::HoneCountForcedToOne,
        &["122.1j"],
        &["hone-counters-pump-the-equipped-creature"],
    ),
    (
        M::TrampleWalkerShareIgnoresChoice,
        &["702.19c"],
        &[
            "trample-over-planeswalkers-seat-divides-the-excess-with-the-controller",
            "trample-over-planeswalkers-seat-divides-what-the-blocker-leaves",
        ],
    ),
    (
        M::ReadAheadAskedAfterReplacements,
        &["702.155b", "614.12"],
        &["read-ahead-a-counter-doubler-doubles-the-chosen-number"],
    ),
    (
        M::OneTypeArmUnread,
        &["605.3a", "601.2g"],
        &[
            "a-proved-two-of-one-colour-arm-pays-any-one-colour",
            "two-sources-of-two-of-one-colour-each-pick-their-own-colour",
        ],
    ),
    (
        M::RiotHasteIgnored,
        &["702.136a"],
        &["a-real-riot-creature-enters-with-a-counter-or-haste"],
    ),
    (
        M::RiotHasteKeepsCounter,
        &["702.136a"],
        &["a-real-riot-creature-enters-with-a-counter-or-haste"],
    ),
    (
        M::RiotAskedAfterReplacements,
        &["702.136a"],
        &["a-real-riot-choice-comes-before-a-counter-doubler"],
    ),
    (
        M::PutEffectStampedFirst,
        &["613.7n"],
        &["a-put-creatures-own-set-is-older-than-the-putting-effect"],
    ),
    (
        M::CommanderMvHiddenZonesUnread,
        &["903.3e"],
        &["a-real-commander-mv-pump-reads-the-commander-in-hand-and-library"],
    ),
    (
        M::CantBeCounteredIgnored,
        &["113.6g", "101.2"],
        &["a-real-cant-be-countered-ability-works-on-the-stack"],
    ),
    (
        M::CantBeCopiedIgnored,
        &["101.2"],
        &[
            "a-real-spell-that-cant-be-copied-is-not-copied-by-another-copy-spell",
            "a-real-ability-that-cant-be-copied-is-a-target-for-its-like-and-is-not-copied",
            "a-real-countered-ability-that-cant-be-copied-is-not-copied-as-it-last-was",
        ],
    ),
    (
        M::RealFlexPipsUnread,
        &["107.4e"],
        &["a-real-spell-costing-only-a-hybrid-symbol-needs-that-mana"],
    ),
    (
        M::CastFlexOptionUnfiltered,
        &["107.4e"],
        &["a-hybrid-option-the-pool-cannot-pay-is-not-announced-for-a-spell"],
    ),
    (
        M::OneTapCountsEachClass,
        &["605.3a", "601.2g"],
        &["a-land-taps-once-for-one-of-its-two-mana-abilities"],
    ),
    (
        M::AttackedBlockerKeepsBlocking,
        &["506.4d"],
        &["a-blocker-that-is-only-a-planeswalker-now-takes-no-damage-from-the-blocked-attacker"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AttackedBlockerLeavesCombat, "gx-core::control::combat"),
    (M::AttackedBlockerKeepsBlocking, "gx-core::control::combat"),
    (M::BlockerRoleRejectsAttackedRow, "gx-core::control::combat"),
    (M::AnnounceXUnfiltered, "gx-core::control::cast::announce"),
    (M::FillFrameSkipsRegisters, "gx-core::filter_cx::regs"),
    (M::PropOfDropsLki, "gx-core::filter_cx::read"),
    (M::GroupSumDropsDeparted, "gx-core::filter_cx::read"),
    (M::CountOperandReadsZero, "gx-core::filter_cx::read"),
    (M::TallyOperandReadsZero, "gx-core::filter_cx::read"),
    (M::CounterOperandReadsZero, "gx-core::filter_cx::read"),
    (M::CommanderReturnNotRecorded, "gx-state::event::emit::commander"),
    (M::HoneCountForcedToOne, "gx-view::chars"),
    (M::TrampleWalkerShareIgnoresChoice, "gx-core::control::combat"),
    (M::ReadAheadAskedAfterReplacements, "gx-core::act"),
    (M::OneTypeArmUnread, "gx-core::control::activate::potential"),
    (M::RiotHasteIgnored, "gx-view::ce::riot"),
    (M::RiotHasteKeepsCounter, "gx-core::control::replace"),
    (M::RiotAskedAfterReplacements, "gx-core::act::entering"),
    (M::PutEffectStampedFirst, "gx-state::event::emit::ce"),
    (M::CommanderMvHiddenZonesUnread, "gx-view::chars"),
    (M::CantBeCounteredIgnored, "gx-core::exec::zone_ops"),
    (M::CantBeCopiedIgnored, "gx-core::exec::copy_original"),
    (M::RealFlexPipsUnread, "gx-core::control::env"),
    (M::CastFlexOptionUnfiltered, "gx-core::control::cast::flex"),
    (M::OneTapCountsEachClass, "gx-core::control::activate::potential"),
];
