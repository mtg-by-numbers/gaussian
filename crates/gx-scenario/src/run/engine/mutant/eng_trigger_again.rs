// group: EngTriggerAgain + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_trigger_again`: the engine points for
//! an ability that triggers an additional time (CR 603.2d) or not at all (CR 101.2). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngTriggerAgain;
    /// The observe step reads no extra-trigger ability: an ability triggers
    /// once however many permanents make it trigger again (CR 603.2d).
    TriggersOnceOnly,
    /// A state trigger never triggers an additional time (CR 603.2d, 603.8).
    StateTriggersNeverAgain,
    /// Two extra-trigger permanents multiply their triggers instead of adding
    /// them (CR 603.2d).
    ExtraTriggersMultiply,
    /// An extra-trigger ability that names a cause doubles every event the
    /// ability hears, not only that one (CR 603.2d).
    ExtraTriggerIgnoresCause,
    /// Each extra copy of a leading match counts against the 32 members of its
    /// "one or more" group, so the last members of a large batch are dropped
    /// (CR 603.2c, 603.2d).
    ExtraCopiesCountAsMembers,
    /// An extra-trigger permanent's source filter cannot tell the permanent
    /// from others, so "another creature" includes the permanent itself
    /// (CR 603.2d).
    ExtraTriggerSourceUnread,
    /// Only the first copy of a combat-damage trigger made to happen again
    /// reads the sum of the batch; the later copies read the first hit
    /// (CR 603.2c, 603.2d).
    ExtraCopyDamageSumFirstOnly,
    /// An extra-trigger ability that names a step doubles the triggers of
    /// every step, not only that one (CR 603.2d, 603.2b).
    ExtraTriggerAnyStep,
    /// An extra-trigger ability that names a spell cast by one seat hears
    /// every seat's casts (CR 603.2d).
    ExtraTriggerCastAnySeat,
    /// An extra-trigger ability that names a permanent turned face up also
    /// hears a transform (CR 603.2d, 701.28b).
    ExtraTriggerFaceUpHearsTransform,
    /// An extra-trigger ability limited to "as long as" a condition holds
    /// makes the trigger happen again while the condition is false too
    /// (CR 603.2d, 611.3a).
    ExtraTriggerIgnoresCondition,
    /// A trigger the engine makes for a keyword or a door is not counted: an
    /// extra-trigger ability leaves exalted, ward, flanking, decayed, enlist,
    /// a Siege's defeat and the "when you do" of an exerted attacker at one (CR 603.2d, 702.83a).
    ExtraTriggersSkipKeywords,
    /// A permanent that says creatures entering or dying cause no ability to trigger is not
    /// heard: the abilities trigger (CR 101.2, 603.2).
    StoppedTriggersTrigger,
    /// Such a permanent stops no delayed triggered ability (CR 101.2, 603.7a).
    StoppedTriggersNotDelayed,
    /// Such a permanent that names one side's permanents stops the abilities of every permanent
    /// (CR 101.2, 603.2).
    StoppedTriggersOfEverybody,
    /// A cause that names entering or dying also covers the abilities that hear a land played or a
    /// permanent sacrificed, which is another event of the same move (CR 603.2, 305.1, 701.21a).
    MoveCauseOfEveryKind,
    /// "A triggered ability of a permanent" is one of a card in any zone too (CR 110.1, 603.2d).
    TriggerRowsReachEveryZone,
    /// A card "put into a graveyard from anywhere" hears its own dying (CR 603.6c, 603.10a).
    OwnGraveyardTriggerIsDying,
    /// "Except the first one they draw in each of their draw steps" hears that one too (wrong, CR 504.1).
    LaterDrawIsEveryDraw,
    /// "Less than its mana value" reads the mana value of the ability's source (wrong, CR 202.3).
    ManaSpentAgainstTheSourcesValue,
    /// "A spell that targets an opponent" is tested without the targets of the spell (wrong, CR 115.1).
    CastTargetsUnread,
    /// An extra-trigger ability that names emblems you own skips emblems in the command zone (wrong, CR 114.2, 603.2d).
    ExtraTriggerSkipsEmblems,
    /// A made extra-trigger rule (a continuous effect's `CreateTriggerRule`, CR 603.2d, 611.2b) is not counted.
    MadeExtraTriggersUncounted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LaterDrawIsEveryDraw, "later-draw-is-every-draw"),
    (M::ManaSpentAgainstTheSourcesValue, "mana-spent-against-the-sources-value"),
    (M::CastTargetsUnread, "cast-trigger-targets-unread"),
    (M::TriggersOnceOnly, "extra-triggers-once-only"),
    (M::StateTriggersNeverAgain, "state-triggers-never-again"),
    (M::ExtraTriggersMultiply, "extra-triggers-multiply"),
    (M::ExtraTriggerIgnoresCause, "extra-trigger-ignores-cause"),
    (M::ExtraCopiesCountAsMembers, "extra-copies-count-as-members"),
    (M::ExtraTriggerSourceUnread, "extra-trigger-source-unread"),
    (M::ExtraCopyDamageSumFirstOnly, "extra-copy-damage-sum-first-only"),
    (M::ExtraTriggerAnyStep, "extra-trigger-any-step"),
    (M::ExtraTriggerCastAnySeat, "extra-trigger-cast-any-seat"),
    (M::ExtraTriggerFaceUpHearsTransform, "extra-trigger-face-up-hears-set-face"),
    (M::ExtraTriggerIgnoresCondition, "extra-trigger-ignores-condition"),
    (M::ExtraTriggersSkipKeywords, "extra-triggers-skip-keywords"),
    (M::StoppedTriggersTrigger, "stopped-triggers-trigger"),
    (M::StoppedTriggersNotDelayed, "stopped-triggers-not-delayed"),
    (M::StoppedTriggersOfEverybody, "stopped-triggers-of-everybody"),
    (M::MoveCauseOfEveryKind, "move-cause-of-every-kind"),
    (M::TriggerRowsReachEveryZone, "trigger-rows-reach-every-zone"),
    (M::OwnGraveyardTriggerIsDying, "own-graveyard-trigger-is-dying"),
    (M::ExtraTriggerSkipsEmblems, "extra-trigger-skips-emblems"),
    (M::MadeExtraTriggersUncounted, "made-extra-triggers-uncounted"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::LaterDrawIsEveryDraw, &["700.1"], &["a-real-creature-hears-every-draw-of-a-player-in-another-players-draw-step", "a-real-creature-hears-three-of-the-four-cards-of-a-draw-doubled-twice"]),
    (M::ManaSpentAgainstTheSourcesValue, &["608.2k"], &["a-real-creature-makes-an-opponent-lose-what-a-spell-cost-below-its-mana-value"]),
    (M::CastTargetsUnread, &["700.1"], &["a-real-creature-grows-for-a-spell-at-an-opponent-or-their-creature-and-not-at-its-own-side", "a-real-enchantment-draws-for-an-opponents-spell-at-its-player-or-their-creature"]),
    (
        M::TriggersOnceOnly,
        &["603.2d"],
        &["an-extra-trigger-permanent-makes-an-enter-trigger-happen-once-more"],
    ),
    (
        M::StateTriggersNeverAgain,
        &["603.2d", "603.8"],
        &["a-state-trigger-triggers-an-additional-time"],
    ),
    (
        M::ExtraTriggersMultiply,
        &["603.2d"],
        &["an-extra-trigger-permanent-makes-an-enter-trigger-happen-once-more"],
    ),
    (
        M::ExtraTriggerIgnoresCause,
        &["603.2d"],
        &[
            "an-extra-trigger-named-for-creatures-ignores-other-permanents-entering",
            "an-extra-trigger-on-an-attack-leaves-an-entering-creature-alone",
        ],
    ),
    (
        M::ExtraCopiesCountAsMembers,
        &["603.2d"],
        &["extra-copies-leave-room-for-thirty-two-group-members"],
    ),
    (
        M::ExtraTriggerSourceUnread,
        &["603.2d"],
        &["a-real-wolf-doubles-another-wolfs-trigger-but-not-its-own"],
    ),
    (
        M::ExtraCopyDamageSumFirstOnly,
        &["603.2d"],
        &["two-attackers-hitting-a-seat-give-every-extra-damage-trigger-the-whole-sum"],
    ),
    (
        M::ExtraTriggerAnyStep,
        &["603.2d"],
        &["an-extra-trigger-on-an-upkeep-leaves-an-end-step-trigger-alone"],
    ),
    (
        M::ExtraTriggerCastAnySeat,
        &["603.2d"],
        &["an-extra-trigger-on-an-opponents-cast-leaves-your-cast-alone"],
    ),
    (
        M::ExtraTriggerFaceUpHearsTransform,
        &["603.2d"],
        &["an-extra-trigger-on-a-turn-face-up-leaves-a-transform-alone"],
    ),
    (
        M::ExtraTriggerIgnoresCondition,
        &["603.2d"],
        &[
            "a-real-unequipped-creature-does-not-make-its-own-trigger-happen-again",
            "a-real-enchantment-with-its-second-word-makes-a-token-and-doubles-no-attack-trigger",
        ],
    ),
    (
        M::ExtraTriggersSkipKeywords,
        &["603.2d"],
        &[
            "a-real-creature-doubles-the-exalted-of-a-small-creature",
            "a-real-creature-doubles-the-when-you-do-trigger-of-an-exerted-attacker",
            "a-real-wolf-doubles-the-defeat-trigger-of-a-siege",
        ],
    ),
    (M::StoppedTriggersTrigger, &["101.2"], &["a-real-artifact-keeps-an-entering-creature-from-triggering-anything", "a-real-creature-that-dies-with-another-stops-both-dies-triggers"]),
    (M::StoppedTriggersNotDelayed, &["101.2"], &["a-real-delayed-trigger-waits-on-while-dying-causes-no-trigger"]),
    (M::StoppedTriggersOfEverybody, &["101.2"], &["a-real-praetor-stops-only-the-abilities-of-its-opponents-permanents"]),
    (M::MoveCauseOfEveryKind, &["101.2"], &["a-real-land-creature-is-played-though-entering-causes-no-trigger", "a-real-sacrifice-is-heard-though-dying-causes-no-trigger"]),
    (
        M::TriggerRowsReachEveryZone,
        &["101.2", "603.2d"],
        &[
            "a-real-graveyard-card-triggers-though-permanents-of-opponents-do-not",
            "a-real-graveyard-card-triggers-once-though-permanents-trigger-twice",
        ],
    ),
    (
        M::OwnGraveyardTriggerIsDying,
        &["101.2"],
        &[
            "a-real-creature-hears-its-own-way-to-the-graveyard-though-dying-is-unheard",
            "a-real-creature-with-both-triggers-keeps-only-the-graveyard-one",
        ],
    ),
    (
        M::ExtraTriggerSkipsEmblems,
        &["603.2d"],
        &["a-real-equipment-doubles-death-triggers-of-the-equipped-creature-and-your-emblem"],
    ),
    (
        M::MadeExtraTriggersUncounted,
        &["603.2d"],
        &[
            "a-made-row-extra-trigger-plain",
            "a-made-row-extra-trigger-two-copies",
            "a-made-row-controller-changed",
            "a-made-row-extra-trigger-own-targets",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LaterDrawIsEveryDraw, "gx-core::trigger::cond::nth"),
    (M::ManaSpentAgainstTheSourcesValue, "gx-core::trigger::cond::arms"),
    (M::CastTargetsUnread, "gx-core::trigger::program"),
    (M::TriggersOnceOnly, "gx-core::trigger::again"),
    (M::StateTriggersNeverAgain, "gx-core::trigger::again"),
    (M::ExtraTriggersMultiply, "gx-core::trigger::again"),
    (M::ExtraTriggerIgnoresCause, "gx-core::trigger::again"),
    (M::ExtraCopiesCountAsMembers, "gx-core::trigger::group"),
    (M::ExtraTriggerSourceUnread, "gx-core::trigger::again"),
    (M::ExtraCopyDamageSumFirstOnly, "gx-core::trigger::dmgtrig"),
    (M::ExtraTriggerAnyStep, "gx-core::trigger::again"),
    (M::ExtraTriggerCastAnySeat, "gx-core::trigger::again"),
    (M::ExtraTriggerFaceUpHearsTransform, "gx-core::trigger::again"),
    (M::ExtraTriggerIgnoresCondition, "gx-core::trigger::again"),
    (M::ExtraTriggersSkipKeywords, "gx-core::trigger::again"),
    (M::StoppedTriggersTrigger, "gx-core::trigger::again"),
    (M::StoppedTriggersNotDelayed, "gx-core::trigger::again"),
    (M::StoppedTriggersOfEverybody, "gx-core::trigger::again"),
    (M::MoveCauseOfEveryKind, "gx-core::trigger::again"),
    (M::TriggerRowsReachEveryZone, "gx-core::trigger::again"),
    (M::OwnGraveyardTriggerIsDying, "gx-core::trigger::again"),
    (M::ExtraTriggerSkipsEmblems, "gx-core::trigger::again"),
    (M::MadeExtraTriggersUncounted, "gx-core::trigger::again"),
];
