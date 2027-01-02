//! `gx-scenario::run::engine::mutant::eng_keyword`: engine points for keyword
//! rules whose behaviour sits in `gx-core` (CR 702.33g, 701.19c, 702.100a, 702.93a, 702.79a, 702.85a,
//! 113.6k, 702.74a, 113.6b, 702.109a, 702.152a, 702.27a). A variant is
//! a one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only. To add one: a variant, a
//! `POINTS` row, a `SCOPED` row, a `HOMES` row and the `on(..)` call site.

group! {
    EngKeyword;
    /// A spell that was not kicked still announces its kicked-only target
    /// (CR 702.33g, 601.2c).
    UnkickedAnnouncesKickedTarget,
    /// A kick whose kicked-only target has no legal candidate is still offered
    /// (CR 702.33g, 601.2c).
    KickDeadEndUnchecked,
    /// A kick whose kicked-only target reads an earlier target ("another target ...") is
    /// judged without it, so one creature in play still offers the kick (CR 702.33g, 601.2c,
    /// 115.3).
    KickDeadEndReadsNoTargets,
    /// The first target of a spell that was not kicked is listed as if a kicked-only
    /// target after it would be chosen, so it offers nothing when that one has no
    /// candidate (CR 702.33g, 601.2c).
    UnkickedLookaheadReadsKickedTarget,
    /// A kicked divided spell still checks its unkicked-only target when listed (CR 601.2b, 601.2c,
    /// 702.33d).
    DividedKickedChecksUnkickedTarget,
    /// A gift promise whose required gift-only target has no legal candidate is
    /// still offered (CR 702.174m, 601.2c, 734.1).
    GiftDeadEndUnchecked,
    /// A regeneration shield replaces a destruction that can't be regenerated
    /// (CR 701.19c).
    NoRegenShieldApplies,
    /// "Can't be regenerated this turn" is not asked when a permanent would be destroyed (CR 701.19c).
    RegenerationBanUnread,
    /// A reselected attacker may be pointed at its own controller (CR 508.7c).
    ReselectOffersAttackingSeat,
    /// A trigger's subject test reads no characteristic of its source, so
    /// "greater than this creature's power" compares with 0 even when the
    /// source is a noncreature (CR 702.100a, 702.100c, 603.2).
    TriggerOperandUnread,
    /// A trigger's count of one kind of counter on its subject as it last
    /// existed reads none, so a creature that had one returns again (CR
    /// 603.10a, 702.93a, 702.79a).
    SubjectCountersReadNone,
    /// A card put onto the battlefield "with a counter on it" enters with
    /// none (CR 122.6, 702.93a, 702.79a).
    PutCounterDropped,
    /// A spell on the stack lists no "when you cast this spell" row, so
    /// cascade never triggers (CR 702.85a, 113.6k).
    OwnCastStackRowUnlisted,
    /// A newly cast spell is not a new trigger source for the no-listener
    /// test, so its cast row is missed by a stale index (CR 702.85a).
    CastSpellNotANewSource,
    /// "If its evoke cost was paid" holds for a permanent cast for its mana
    /// cost, so it is sacrificed (CR 702.74a, 603.4).
    AltPaidCondIgnored,
    /// A spell cast from a graveyard by its own permission is not known as that (wrong, CR 601.3).
    OwnYardCastNotMarked,
    /// A card in its owner's graveyard lists no trigger, so a trigger that
    /// says it works there never triggers (CR 113.6b).
    GraveyardTriggerUnlisted,
    /// Dash's or blitz's rider applies to a spell cast for its mana cost: it
    /// returns or is sacrificed at the next end step (CR 702.109a, 702.152a).
    AltRiderIgnoresPayment,
    /// A permanent cast for its dash or blitz cost has no haste (CR 702.109a,
    /// 702.152a).
    AltHasteIgnored,
    /// Dash's end-step trigger sacrifices the permanent instead of returning
    /// it to its owner's hand (CR 702.109a).
    DashReturnSacrifices,
    /// Blitz's end-step trigger sacrifices the permanent although another
    /// seat controls it (CR 701.21a, 702.152a).
    BlitzSacksStolen,
    /// A spell cast without its buyback cost goes to its owner's hand as it
    /// resolves (CR 702.27a).
    BuybackIgnoresPayment,
    /// A bought-back spell that does not resolve goes to its owner's hand
    /// (CR 702.27a, 608.2b).
    BuybackIgnoresResolution,
    /// A warped card is castable from exile during the same turn it was exiled
    /// (CR 702.185a, 702.185b).
    WarpedCastSameTurn,
    /// Warp's alternative cost is offered when casting from exile instead of
    /// only from the hand (CR 702.185a).
    WarpCostFromExile,
    /// Umbra armor removes damage from the enchanted permanent but fails to
    /// destroy the source Aura (CR 702.89a).
    UmbraArmorKeepsAura,
    /// Unblocked-attacker filter holds before blockers are declared (CR 702.49c).
    NinjutsuBeforeBlockers,
    /// Unblocked-attacker filter accepts blocked attackers (CR 702.49a, 509.1h).
    NinjutsuAllowsBlocked,
    /// Ninjutsu's cost skips binding the returned attacker's defender (CR 702.49c).
    NinjutsuDropsDefender,
    /// Commander ninjutsu works from a hand alone, not the command zone (CR 702.49d).
    CommandAbilityHandOnly,
    /// An ability that works from exile is offered to every player, not to the card's owner (wrong, CR 602.2).
    ExiledAbilityForAnyone,
    /// A ninjutsu card is not shown when its ability is announced (CR 702.49b).
    NinjutsuSourceUnrevealed,
    /// A ninjutsu card stays shown after its ability leaves the stack (CR 702.49b).
    NinjutsuRevealPersists,
    /// A card shown for two abilities from the hand is hidden as the first of them leaves the stack
    /// (CR 602.2a, 701.20a).
    FirstAbilityHidesTheCard,
    /// A copy of the ability a card in hand was shown for shows it on (CR 602.2a, 707.10).
    CopiedAbilityShowsTheCard,
    /// A card in hand shown for an ability stays shown when the turn ends with that ability on the stack
    /// (CR 701.20a, 725.1b).
    EndedTurnLeavesTheCardShown,
    /// The mana value of a spell stops at 255, whatever its X (CR 202.3e).
    ManaValueStopsAt255,
    /// Umbra armor's replacement-destroyed Aura is collected into a `MOVE_SET`
    /// destroy batch as if it were an original member (CR 702.89a, 608.2c).
    UmbraAuraCountedInBatch,
    /// `MOVE_SET` with `Cause::Destroy` drops destroyed members redirected to
    /// exile by a graveyard replacement (CR 701.8a, 614.1a).
    DestroyBatchDropsRedirected,
    /// `MOVE_SET` with `Cause::Discard` drops discarded members that a
    /// replacement exiled (CR 701.50a, 702.35a).
    DiscardBatchDropsRedirected,
    /// The card an effect put into a graveyard is not found where a replacement put it instead (CR
    /// 400.7j, 614.6).
    FoundInPublicIsDropped,
    /// An ability a permanent gives to the spells cast keeps the permanent as
    /// its source instead of the spell (CR 113.7, 702.85a).
    GivenAbilitySourceIsTheGiver,
    /// `MOVE_SET` with `Cause::Sacrifice` drops sacrificed members that a
    /// replacement sent to another zone (CR 701.21a, 614.1a).
    SacrificeBatchDropsRedirected,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::UnkickedAnnouncesKickedTarget, "unkicked-announces-kicked-target"),
    (M::KickDeadEndUnchecked, "kick-dead-end-unchecked"),
    (M::KickDeadEndReadsNoTargets, "kick-dead-end-reads-no-targets"),
    (M::UnkickedLookaheadReadsKickedTarget, "unkicked-lookahead-reads-kicked-target"),
    (M::DividedKickedChecksUnkickedTarget, "divided-kicked-checks-unkicked-target"),
    (M::GiftDeadEndUnchecked, "gift-dead-end-unchecked"),
    (M::NoRegenShieldApplies, "no-regen-shield-applies"),
    (M::RegenerationBanUnread, "regeneration-ban-unread"),
    (M::ReselectOffersAttackingSeat, "reselect-offers-attacking-seat"),
    (M::TriggerOperandUnread, "trigger-operand-unread"),
    (M::SubjectCountersReadNone, "subject-counters-read-none"),
    (M::PutCounterDropped, "put-counter-dropped"),
    (M::OwnCastStackRowUnlisted, "own-cast-stack-row-unlisted"),
    (M::CastSpellNotANewSource, "cast-spell-not-a-new-source"),
    (M::AltPaidCondIgnored, "alt-paid-cond-ignored"),
    (M::OwnYardCastNotMarked, "own-yard-cast-not-marked"),
    (M::GraveyardTriggerUnlisted, "graveyard-trigger-unlisted"),
    (M::AltRiderIgnoresPayment, "alt-rider-ignores-payment"),
    (M::AltHasteIgnored, "alt-haste-ignored"),
    (M::DashReturnSacrifices, "dash-return-sacrifices"),
    (M::BlitzSacksStolen, "blitz-sacks-stolen"),
    (M::BuybackIgnoresPayment, "buyback-ignores-payment"),
    (M::BuybackIgnoresResolution, "buyback-ignores-resolution"),
    (M::WarpedCastSameTurn, "warped-cast-same-turn"),
    (M::WarpCostFromExile, "warp-cost-from-exile"),
    (M::UmbraArmorKeepsAura, "umbra-armor-keeps-aura"),
    (M::NinjutsuBeforeBlockers, "ninjutsu-before-blockers"),
    (M::NinjutsuAllowsBlocked, "ninjutsu-allows-blocked"),
    (M::NinjutsuDropsDefender, "ninjutsu-drops-defender"),
    (M::CommandAbilityHandOnly, "command-ability-hand-only"),
    (M::ExiledAbilityForAnyone, "exiled-ability-for-anyone"),
    (M::NinjutsuSourceUnrevealed, "ninjutsu-source-unrevealed"),
    (M::NinjutsuRevealPersists, "ninjutsu-reveal-persists"),
    (M::FirstAbilityHidesTheCard, "first-ability-hides-the-card"),
    (M::CopiedAbilityShowsTheCard, "copied-ability-shows-the-card"),
    (M::EndedTurnLeavesTheCardShown, "ended-turn-leaves-the-card-shown"),
    (M::ManaValueStopsAt255, "mana-value-stops-at-255"),
    (M::UmbraAuraCountedInBatch, "umbra-aura-counted-in-batch"),
    (M::DestroyBatchDropsRedirected, "destroy-batch-drops-redirected"),
    (M::DiscardBatchDropsRedirected, "discard-batch-drops-redirected"),
    (M::FoundInPublicIsDropped, "found-in-public-is-dropped"),
    (M::SacrificeBatchDropsRedirected, "sacrifice-batch-drops-redirected"),
    (M::GivenAbilitySourceIsTheGiver, "given-ability-source-is-the-giver"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UnkickedAnnouncesKickedTarget,
        &["702.33g", "601.4"],
        &[
            "an-unkicked-spell-announces-no-kicked-only-target",
            "a-real-exile-spell-takes-a-creature-only-if-it-was-kicked",
        ],
    ),
    (
        M::UnkickedAnnouncesKickedTarget,
        &["601.4"],
        &["an-unkicked-spell-announces-no-kicked-only-target"],
    ),
    (
        M::KickDeadEndUnchecked,
        &["702.33", "702.33g"],
        &["a-kick-with-no-legal-kicked-only-target-is-not-offered"],
    ),
    (
        M::KickDeadEndReadsNoTargets,
        &["702.33g"],
        &["a-real-kicker-spell-whose-second-target-excludes-the-first-is-not-offered-kicked-with-one-creature"],
    ),
    (
        M::UnkickedLookaheadReadsKickedTarget,
        &["702.33g"],
        &["a-real-kicker-spell-unkicked-lists-its-first-target-though-a-kicked-one-has-no-choice"],
    ),
    (
        M::GiftDeadEndUnchecked,
        &["702.174", "702.174m"],
        &["a-gift-with-no-legal-gift-only-target-is-not-offered"],
    ),
    (
        M::NoRegenShieldApplies,
        &["701.19c"],
        &[
            "a-destroy-that-cant-be-regenerated-ignores-the-shield",
            "cant-be-regenerated-does-not-stop-the-regenerate-ability",
        ],
    ),
    (
        M::RegenerationBanUnread,
        &["701.19c"],
        &[
            "a-real-creature-that-cant-be-regenerated-leaves-its-shield-unused",
            "real-damage-that-forbids-regenerating-kills-what-had-a-shield",
        ],
    ),
    (
        M::ReselectOffersAttackingSeat,
        &["508.7c"],
        &["a-reselect-cannot-name-the-controller-or-a-defender-out-of-range", "a-reselected-attacker-attacks-the-new-defender-but-did-not-attack-again"],
    ),
    (
        M::TriggerOperandUnread,
        &["702.100a"],
        &["a-real-evolve-creature-grows-on-greater-power-or-toughness"],
    ),
    (
        M::TriggerOperandUnread,
        &["702.100c"],
        &["a-noncreature-cannot-evolve-or-trigger-evolve"],
    ),
    (
        M::SubjectCountersReadNone,
        &["702.93", "702.93a", "702.79", "702.79a"],
        &["a-real-undying-creature-returns-once-with-a-counter", "a-real-persist-creature-returns-once-with-a-counter"],
    ),
    (
        M::PutCounterDropped,
        &["702.93", "702.93a", "702.79", "702.79a", "122.6"],
        &[
            "a-real-undying-creature-returns-once-with-a-counter",
            "a-real-persist-creature-returns-once-with-a-counter",
            "a-graveyard-ability-costs-less-if-an-opponent-controls-four-nonbasic-lands",
        ],
    ),
    (
        M::OwnCastStackRowUnlisted,
        &["702.85", "702.85a"],
        &[
            "a-real-cascade-spell-casts-the-first-cheaper-card",
            "a-real-cascade-card-not-cast-goes-to-the-bottom",
            "a-real-countered-cascade-spell-still-cascades-by-its-last-mana-value",
        ],
    ),
    (
        M::OwnCastStackRowUnlisted,
        &["113.6k"],
        &["a-real-when-you-cast-this-spell-trigger-resolves-before-the-spell"],
    ),
    (
        M::AltPaidCondIgnored,
        &["702.74a"],
        &["a-real-evoke-creature-cast-for-its-mana-cost-stays"],
    ),
    (M::AltPaidCondIgnored, &["702.152a"], &["a-real-blitz-creature-cast-for-its-mana-cost-dies-without-a-draw"]),
    (M::OwnYardCastNotMarked, &["614.1c"], &["a-real-creature-cast-from-a-graveyard-by-its-own-permission-enters-with-a-counter", "a-real-creature-cast-from-a-graveyard-by-its-own-permission-is-exiled-when-it-dies"]),
    (M::AltPaidCondIgnored, &["614.1c"], &["a-real-creature-cast-from-a-graveyard-by-its-own-permission-enters-with-a-counter", "a-real-creature-cast-from-a-graveyard-by-another-permission-has-no-counter-of-its-own"]),
    (M::AltPaidCondIgnored, &["702.137a"], &["a-real-spectacle-creature-triggers-only-when-cast-for-its-spectacle-cost"]),
    (M::AltRiderIgnoresPayment, &["702.109a"], &["a-real-dash-creature-cast-for-its-mana-cost-stays"]),
    (M::AltRiderIgnoresPayment, &["702.185a"], &["a-real-warp-creature-cast-for-its-mana-cost-stays"]),
    (
        M::WarpedCastSameTurn,
        &["702.185a", "702.185b"],
        &["a-real-warped-creature-is-exiled-at-the-end-step-and-castable-next-turn"],
    ),
    (
        M::WarpedCastSameTurn,
        &["702.185b"],
        &["a-real-warped-creature-is-exiled-at-the-end-step-and-castable-next-turn"],
    ),
    (
        M::WarpCostFromExile,
        &["702.185a"],
        &["a-real-warped-creature-is-exiled-at-the-end-step-and-castable-next-turn"],
    ),
    (
        M::NinjutsuBeforeBlockers,
        &["702.49c"],
        &["a-real-ninjutsu-creature-enters-attacking-a-planeswalker-unblocked"],
    ),
    (
        M::NinjutsuAllowsBlocked,
        &["702.49", "702.49a"],
        &["a-real-ninjutsu-creature-enters-attacking-a-planeswalker-unblocked"],
    ),
    (
        M::NinjutsuDropsDefender,
        &["702.49c"],
        &["a-real-ninjutsu-creature-enters-attacking-a-planeswalker-unblocked"],
    ),
    (
        M::ExiledAbilityForAnyone,
        &["113.6b"],
        &[
            "a-real-creature-gives-an-exiled-card-an-ability-that-copies-it",
            "a-real-creature-returns-itself-from-exile-at-sorcery-speed",
            "a-real-creature-returns-itself-from-exile-or-from-the-graveyard",
        ],
    ),
    (
        M::CommandAbilityHandOnly,
        &["702.49d"],
        &["a-real-commander-ninjutsu-works-from-the-command-zone"],
    ),
    (
        M::NinjutsuSourceUnrevealed,
        &["702.49b", "113.6b"],
        &[
            "a-real-ninjutsu-card-is-shown-while-its-ability-is-on-the-stack",
            "a-real-land-is-put-from-the-hand-for-a-returned-creature",
        ],
    ),
    (
        M::NinjutsuRevealPersists,
        &["702.49b"],
        &["a-real-ninjutsu-card-is-shown-while-its-ability-is-on-the-stack"],
    ),
    (
        M::FirstAbilityHidesTheCard,
        &["402.3", "702.49b"],
        &[
            "a-real-card-shown-for-two-abilities-stays-shown-until-the-last-leaves",
            "a-real-ninjutsu-card-stays-shown-when-one-of-its-two-abilities-is-countered",
        ],
    ),
    (
        M::CopiedAbilityShowsTheCard,
        &["402.3"],
        &["a-real-card-shown-for-an-ability-is-hidden-while-only-its-copy-waits"],
    ),
    (
        M::EndedTurnLeavesTheCardShown,
        &["402.3"],
        &["a-real-card-shown-for-an-ability-is-hidden-as-the-turn-ends"],
    ),
    (
        M::ManaValueStopsAt255,
        &["202.3e", "107.3"],
        &[
            "a-real-trigger-deals-damage-of-a-mana-value-over-255",
            "a-real-token-has-the-size-of-a-mana-value-over-255",
            "a-real-total-of-mana-values-has-one-over-255",
        ],
    ),
    (
        M::AltHasteIgnored,
        &["702.109a", "702.152a"],
        &[
            "a-real-dashed-creature-has-haste-and-returns-to-hand-at-the-next-end-step",
            "a-real-blitzed-creature-is-sacrificed-at-the-next-end-step-and-draws-a-card",
        ],
    ),
    (M::BlitzSacksStolen, &["702.152a"], &["a-blitzed-creature-another-player-controls-is-not-sacrificed"]),
    (M::DashReturnSacrifices, &["702.109a"], &["a-real-dashed-creature-has-haste-and-returns-to-hand-at-the-next-end-step"]),
    (M::BuybackIgnoresPayment, &["702.27a"], &["a-real-buyback-spell-cast-without-its-buyback-cost-goes-to-the-graveyard"]),
    (M::BuybackIgnoresResolution, &["702.27a"], &["a-real-bought-back-spell-that-does-not-resolve-goes-to-the-graveyard"]),
    (
        M::GraveyardTriggerUnlisted,
        &["113.6b"],
        &["a-real-graveyard-trigger-works-only-from-its-owners-graveyard"],
    ),
    (
        M::GraveyardTriggerUnlisted,
        &["702.29c"],
        &["cycling-this-card-triggers-only-when-it-is-cycled"],
    ),
    (
        M::CastSpellNotANewSource,
        &["702.85a"],
        &[
            "a-real-cascade-spell-casts-the-first-cheaper-card",
            "a-real-cascade-card-not-cast-goes-to-the-bottom",
            "a-real-countered-cascade-spell-still-cascades-by-its-last-mana-value",
        ],
    ),
    (
        M::UmbraArmorKeepsAura,
        &["702.89", "702.89a"],
        &["umbra-armor-replaces-destruction-of-enchanted-permanent"],
    ),
    (
        M::UmbraAuraCountedInBatch,
        &["702.89a"],
        &["umbra-armor-aura-is-excluded-from-destroy-set-count"],
    ),
    (
        M::DestroyBatchDropsRedirected,
        &["701.8a", "614.1a"],
        &["redirected-destruction-still-counts-as-destroyed-this-way"],
    ),
    (
        M::FoundInPublicIsDropped,
        &["607.2a", "400.7j"],
        &["a-real-artifact-reads-the-card-it-put-into-the-graveyard-that-was-exiled-instead"],
    ),
    (
        M::DiscardBatchDropsRedirected,
        &["702.35a", "400.7j", "701.9c"],
        &[
            "a-card-with-madness-discarded-to-connive-still-counts",
            "a-madness-card-discarded-by-an-effect-is-found-in-exile",
            "a-connive-discard-exiled-by-another-permanent-still-counts",
            "a-connive-discard-shuffled-into-the-library-still-counts",
            "a-discard-count-reads-a-card-shuffled-into-the-library",
            "a-discard-test-reads-a-land-another-permanent-exiled",
        ],
    ),
    (
        M::GivenAbilitySourceIsTheGiver,
        &["113.7"],
        &["the-cascade-given-to-a-spell-has-that-spell-as-its-source"],
    ),
    (
        M::SacrificeBatchDropsRedirected,
        &["614.1a", "614.6"],
        &[
            "a-real-upkeep-sacrifice-of-an-artifact-shuffled-away-still-counts",
            "a-real-attack-sacrifice-exiled-by-a-replacement-still-gives-the-bonus",
        ],
    ),
    (
        M::DividedKickedChecksUnkickedTarget,
        &["702.33d"],
        &["a-real-kicked-divided-damage-lists-kicked-only-with-no-creatures"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UnkickedAnnouncesKickedTarget, "gx-core::control::cast::announce"),
    (M::KickDeadEndUnchecked, "gx-core::control::cast::announce"),
    (M::KickDeadEndReadsNoTargets, "gx-core::control::cast::announce"),
    (M::UnkickedLookaheadReadsKickedTarget, "gx-core::control::cast"),
    (M::DividedKickedChecksUnkickedTarget, "gx-core::control::cast::modes"),
    (M::GiftDeadEndUnchecked, "gx-core::control::cast::announce"),
    (M::NoRegenShieldApplies, "gx-core::replace::regen"),
    (M::RegenerationBanUnread, "gx-core::replace::regen"),
    (M::ReselectOffersAttackingSeat, "gx-core::control::combat::reselect"),
    (M::TriggerOperandUnread, "gx-core::trigger::operand"),
    (M::SubjectCountersReadNone, "gx-core::trigger::cond"),
    (M::PutCounterDropped, "gx-core::exec::library"),
    (M::OwnCastStackRowUnlisted, "gx-view::trig_index::stack_rows"),
    (M::CastSpellNotANewSource, "gx-view::trig_index::hear"),
    (M::AltPaidCondIgnored, "gx-core::trigger::cond"),
    (M::OwnYardCastNotMarked, "gx-core::control::cast::origin"),
    (M::GraveyardTriggerUnlisted, "gx-view::trig_index::rebuild"),
    (M::AltRiderIgnoresPayment, "gx-core::control::cast::origin::rider"),
    (M::AltHasteIgnored, "gx-view::ce::riot"),
    (M::DashReturnSacrifices, "gx-core::trigger::inherent"),
    (M::BlitzSacksStolen, "gx-core::trigger::inherent"),
    (M::BuybackIgnoresPayment, "gx-core::control::cast::origin::rider"),
    (M::BuybackIgnoresResolution, "gx-core::control::cast::origin::rider"),
    (M::WarpedCastSameTurn, "gx-core::control::cast::origin::exile_permit"),
    (M::WarpCostFromExile, "gx-core::control::cast::origin::alt_cast"),
    (M::UmbraArmorKeepsAura, "gx-core::replace::regen"),
    (M::NinjutsuBeforeBlockers, "gx-core::control::combat::defended"),
    (M::NinjutsuAllowsBlocked, "gx-core::control::combat::defended"),
    (M::NinjutsuDropsDefender, "gx-core::control::activate::costs::power_x"),
    (M::CommandAbilityHandOnly, "gx-core::control::activate::hand"),
    (M::ExiledAbilityForAnyone, "gx-core::control::activate::hand"),
    (M::NinjutsuSourceUnrevealed, "gx-core::control::activate::hand"),
    (M::NinjutsuRevealPersists, "gx-core::control::activate::hand"),
    (M::FirstAbilityHidesTheCard, "gx-core::control::activate::hand"),
    (M::CopiedAbilityShowsTheCard, "gx-core::control::activate::hand"),
    (M::EndedTurnLeavesTheCardShown, "gx-core::exec::turns"),
    (M::ManaValueStopsAt255, "gx-view::chars::base"),
    (M::UmbraAuraCountedInBatch, "gx-core::replace::regen"),
    (M::DestroyBatchDropsRedirected, "gx-core::exec::sets"),
    (M::DiscardBatchDropsRedirected, "gx-core::exec::sets"),
    (M::FoundInPublicIsDropped, "gx-core::exec::sets"),
    (M::SacrificeBatchDropsRedirected, "gx-core::exec::sets"),
    (M::GivenAbilitySourceIsTheGiver, "gx-core::trigger::observe"),
];
