//! `gx-scenario::run::engine::mutant::r5_block`: engine points for block
//! triggers (CR 509.3a, 509.3c, 509.3f). A variant is a one-line wrong branch
//! in the engine behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    R5Block;
    /// Only the first blocker of an attacker triggers a "blocks" watcher, so
    /// an attacker blocked by two creatures is one block event, not two (CR
    /// 509.3a broken).
    BlockTriggerFirstBlockerOnly,
    /// The declaration of blockers names an attacker once for each blocker it
    /// has, so a "becomes blocked" trigger fires once per blocker (CR 509.3c
    /// broken).
    BlockedFiresPerBlocker,
    /// A block trigger's filter reads the attacker, not the creature that
    /// blocks (CR 509.3f broken).
    BlockFilterReadsTheAttacker,
    /// A creature put onto the battlefield blocking an attacker stages no
    /// blocker-count row, so a count trigger never hears it (CR 509.3e
    /// broken).
    EnteredBlockerCountUnstaged,
    /// A creature removed from combat stages no blocker-count row for the
    /// attackers it blocked (CR 509.3e broken).
    RemovedBlockerCountUnstaged,
    /// A blocker-count change fires a count trigger whose condition already
    /// held before it, not only one it makes true (CR 509.3e, 603.2 broken).
    BlockerChangeRefiresHeldCount,
    /// A blocker that leaves the battlefield or phases out stages no
    /// blocker-count row for the attacker it blocked (CR 509.3e broken).
    DepartedBlockerCountUnstaged,
    /// A "whenever this creature blocks a creature" trigger also hears a
    /// creature an effect puts onto the block, which was never declared as a
    /// blocker (CR 509.3b, 509.4 broken).
    BlocksHearsEntered,
    /// A "blocks a creature" trigger whose body names the attacker reads the
    /// blocker instead, so "that creature" is the trigger's own source (CR
    /// 509.3a, 603.2 broken).
    BlockGroupNamesTheBlocker,
    /// A block pair's "a [quality] creature" is never tested, so the trigger
    /// hears every pair (CR 509.3a, 509.3d broken).
    BlockPairOtherIgnored,
    /// The quality is tested on the row's own creature, not on the other one
    /// of the pair (CR 509.3a, 509.3d broken).
    BlockPairOtherReadsOwn,
    /// A creature that can block an additional creature is offered no second
    /// attacker, so one block event is all it ever makes (CR 509.1a, 509.3b
    /// broken).
    BlockExtraIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::BlockTriggerFirstBlockerOnly,
        "block-trigger-first-blocker-only",
    ),
    (M::BlockedFiresPerBlocker, "blocked-fires-per-blocker"),
    (M::BlockFilterReadsTheAttacker, "block-filter-reads-the-attacker"),
    (
        M::EnteredBlockerCountUnstaged,
        "entered-blocker-count-unstaged",
    ),
    (
        M::RemovedBlockerCountUnstaged,
        "removed-blocker-count-unstaged",
    ),
    (
        M::BlockerChangeRefiresHeldCount,
        "blocker-change-refires-held-count",
    ),
    (
        M::DepartedBlockerCountUnstaged,
        "departed-blocker-count-unstaged",
    ),
    (M::BlocksHearsEntered, "blocks-hears-entered"),
    (M::BlockGroupNamesTheBlocker, "block-group-names-the-blocker"),
    (M::BlockPairOtherIgnored, "block-pair-other-ignored"),
    (M::BlockPairOtherReadsOwn, "block-pair-other-reads-own"),
    (M::BlockExtraIgnored, "block-extra-ignored"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BlockTriggerFirstBlockerOnly,
        &["509.3a"],
        &["every-blocker-of-an-attacker-triggers-a-block-watcher"],
    ),
    (
        M::BlockedFiresPerBlocker,
        &["509.3c"],
        &["a-blocked-trigger-fires-once-however-many-blockers"],
    ),
    (
        M::BlockFilterReadsTheAttacker,
        &["509.3f"],
        &["a-block-trigger-filter-reads-the-blocker-at-the-declaration"],
    ),
    (
        M::EnteredBlockerCountUnstaged,
        &["509.3e"],
        &["an-effect-adding-a-blocker-refires-a-blocker-count-trigger"],
    ),
    (
        M::RemovedBlockerCountUnstaged,
        &["509.3e"],
        &["an-effect-removing-a-blocker-refires-a-blocker-count-trigger"],
    ),
    (
        M::BlockerChangeRefiresHeldCount,
        &["509.3e"],
        &[
            "an-effect-adding-a-blocker-refires-a-blocker-count-trigger",
            "an-effect-removing-a-blocker-refires-a-blocker-count-trigger",
        ],
    ),
    (
        M::DepartedBlockerCountUnstaged,
        &["509.3e"],
        &[
            "a-blocker-leaving-the-battlefield-refires-a-blocker-count-trigger",
            "a-phased-out-blocker-refires-a-blocker-count-trigger",
        ],
    ),
    (
        M::BlocksHearsEntered,
        &["509.3b"],
        &["a-creature-put-onto-the-block-never-blocks-a-creature"],
    ),
    (
        M::BlockGroupNamesTheBlocker,
        &["509.3d"],
        &[
            "a-real-block-pair-trigger-names-the-other-creature",
            "a-block-pair-body-reads-the-other-creatures-toughness",
        ],
    ),
    (
        M::BlockPairOtherIgnored,
        &["509.3d"],
        &["a-real-block-pair-trigger-tests-the-other-creature"],
    ),
    (
        M::BlockPairOtherReadsOwn,
        &["509.3d"],
        &["a-real-block-pair-trigger-tests-the-other-creature"],
    ),
    (
        M::BlockExtraIgnored,
        &["509.3b"],
        &["a-blocker-of-two-attackers-triggers-once-per-attacker"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BlockTriggerFirstBlockerOnly, "gx-core::trigger"),
    (M::BlockedFiresPerBlocker, "gx-core::control::combat"),
    (M::BlockFilterReadsTheAttacker, "gx-core::trigger"),
    (M::EnteredBlockerCountUnstaged, "gx-core::exec"),
    (M::RemovedBlockerCountUnstaged, "gx-core::exec"),
    (M::BlockerChangeRefiresHeldCount, "gx-core::trigger"),
    (M::DepartedBlockerCountUnstaged, "gx-core::act"),
    (M::BlocksHearsEntered, "gx-core::trigger"),
    (M::BlockGroupNamesTheBlocker, "gx-core::trigger"),
    (M::BlockPairOtherIgnored, "gx-core::trigger"),
    (M::BlockPairOtherReadsOwn, "gx-core::trigger"),
    (M::BlockExtraIgnored, "gx-core::control::combat"),
];
