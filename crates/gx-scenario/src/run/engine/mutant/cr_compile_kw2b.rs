//! `gx-scenario::run::engine::mutant::cr_compile_kw2b`: wrong compiles of the dies
//! and enters keywords (Afterlife, Soulshift, Living weapon), and (rules chunk
//! r12) of the partner abilities, the gift kinds and typecycling, and (rules
//! chunk r21) of bushido and "becomes blocked", and (rules chunk r23) of
//! unearth, (rules chunk r27) of madness, (rules chunk r30) of cascade, (rules chunk r32) of evoke, (rules chunk r33) of dash and blitz, (rules chunk r36) of buyback, and (cast-keywords) of squad. A variant is a one-line wrong branch in `gx-front` or
//! `gx-compile` behind `toggle::on("name")`, turned on
//! while the scenario's `oracle` card table is built ([`toggle`] names it).

group! {
    CrCompileKw2b;
    /// The Afterlife Spirit tokens are made without flying (wrong, CR 702.135a).
    AfterlifeTokenNoFlying,
    /// Soulshift N offers Spirit cards of mana value N + 1 or less (wrong, CR
    /// 702.46a).
    SoulshiftBoundOneOver,
    /// Living weapon creates the Germ but never attaches the Equipment (wrong,
    /// CR 702.92a).
    LivingWeaponAttachDropped,
    /// A card's partner ability writes no pairing, so two partners cannot
    /// both be a deck's commander (wrong, CR 702.124a, 702.124h).
    PartnerDropped,
    /// Every "partner—[text]" ability pairs as plain partner, so different
    /// texts and partner combine (wrong, CR 702.124f, 702.124i).
    PartnerTextAsPartner,
    /// A "partner with [name]" ability pairs as plain partner, so it combines
    /// with any other partner ability (wrong, CR 702.124j).
    PartnerWithAsPartner,
    /// The entry search of a "partner with [name]" card finds any card, not the
    /// one it names (wrong, CR 702.124j).
    PartnerWithSearchesAny,
    /// A legendary Background enchantment card is not read as a Background,
    /// so it cannot be a "choose a Background" commander's pair (wrong,
    /// CR 702.124k).
    BackgroundKindDropped,
    /// A gift's instructions name the caster instead of the chosen player, so
    /// the caster gets the Food, card, Fish or Treasure (wrong, CR 702.174d,
    /// 702.174e, 702.174f, 702.174h).
    GiftToCaster,
    /// A typecycling ability draws a card instead of searching, as plain
    /// cycling does (wrong, CR 702.29e).
    TypecyclingDraws,
    /// The card that gives cards in a hand cycling has it in a hand itself (wrong, CR 113.10, 702.29a).
    GivenCyclingIsTheGiversToo,
    /// To discard a card for a cycling cost it was given is not to cycle it (wrong, CR 702.29c).
    GivenCyclingIsAPlainDiscard,
    /// Bushido lowers only its "blocks" trigger, so a bushido creature that
    /// becomes blocked does not grow (wrong, CR 702.45a).
    BushidoBlocksOnly,
    /// Bushido N pumps by N - 1 (wrong, CR 702.45a).
    BushidoOneShort,
    /// A "becomes blocked" row tests no blocker count, so every attacker
    /// triggers at the declaration of blockers, blocked or not (wrong, CR
    /// 509.3c).
    BecomesBlockedEveryAttacker,
    /// Unearth returns the card with haste but never marks it, so it is not
    /// exiled at the end step or instead of leaving (wrong, CR 702.84a).
    UnearthNotMarked,
    /// Unearth may be activated at any time a player has priority, not only
    /// as a sorcery (wrong, CR 702.84a).
    UnearthAnyTime,
    /// The unearthed card does not gain haste (wrong, CR 702.84a).
    UnearthNoHaste,
    /// Madness compiles no discard replacement, so a discarded madness card
    /// goes to the graveyard (wrong, CR 702.35a).
    MadnessNotReplaced,
    /// Modular's dies trigger puts its counters without asking, so its
    /// controller cannot decline (wrong, CR 702.43a).
    ModularNotOptional,
    /// Cascade puts a found card that is not cast into its controller's hand,
    /// as discover does (wrong, CR 702.85a).
    CascadeUncastToHand,
    /// Cascade stops at a nonland card of mana value equal to the spell's,
    /// not only less (wrong, CR 702.85a).
    CascadeAtMost,
    CascadeInstancesMerged,
    /// Cascade/discover cast leg emits an unconditional `CHOOSE_MAY` before
    /// `CAST` instead of `cast_flag::MAY`, posing a dead-end choice when no
    /// face is legally castable (wrong, CR 702.85a, 608.2g, 601.2c).
    CascadeCastChooseMay,
    /// Evoke's enters trigger sacrifices the permanent whether or not its
    /// evoke cost was paid (wrong, CR 702.74a).
    EvokeIfDropped,
    /// Evoke lowers the alternative cost only: an evoked permanent is never
    /// sacrificed (wrong, CR 702.74a).
    EvokeTriggerDropped,
    /// Evoke's sacrifice names the trigger's controller, not the permanent's
    /// current controller (wrong, CR 702.74a).
    EvokeSacrificerIsYou,
    /// Dash lowers the alternative cost only: a dashed creature has no haste
    /// and stays (wrong, CR 702.109a).
    DashRiderDropped,
    /// Blitz lowers without its rider: a blitzed creature has no haste and
    /// is never sacrificed (wrong, CR 702.152a).
    BlitzRiderDropped,
    /// Blitz lowers without "When this creature dies, draw a card" (wrong,
    /// CR 702.152a).
    BlitzDrawDropped,
    /// Buyback lowers the optional additional cost only: a bought-back spell
    /// goes to its owner's graveyard (wrong, CR 702.27a).
    BuybackRiderDropped,
    /// Squad makes one token copy however many times its cost was paid (wrong,
    /// CR 702.157a).
    SquadMakesOne,
    /// Offspring's token copy keeps the card's own size instead of being 1/1
    /// (wrong, CR 702.175a, 707.9b).
    OffspringKeepsSize,
    /// Scavenge drops sorcery timing so it may be activated any time (wrong,
    /// CR 702.97a).
    ScavengeAnyTime,
    /// Scavenge puts one +1/+1 counter instead of the exiled card's power
    /// (wrong, CR 702.97a, 608.2h).
    ScavengeOneCounter,
    /// Scavenge works from hand instead of its owner's graveyard (wrong,
    /// CR 702.97a, 113.6b).
    ScavengeFromHand,
    /// Scavenge drops its self-exile cost so the card stays in the graveyard
    /// (wrong, CR 702.97a).
    ScavengeNoExile,
    /// Graft's trigger moves every +1/+1 counter instead of one (wrong, CR
    /// 702.58a).
    GraftMovesAll,
    /// Graft's trigger moves a +1/+1 counter without asking, so its controller
    /// cannot decline (wrong, CR 702.58a).
    GraftNotOptional,
    /// Graft's trigger drops its intervening "if", so it triggers even with no
    /// +1/+1 counters on the permanent (wrong, CR 702.58a, 603.4).
    GraftNoInterveningIf,
    /// Warp lowers the alternative cost only: a warped permanent is never
    /// exiled at the next end step (wrong, CR 702.185a).
    WarpRiderDropped,
    /// Spectacle lowers as an unconditional alternative cost, ignoring whether
    /// an opponent lost life this turn (wrong, CR 702.137a).
    SpectacleUnconditional,
    /// Ninjutsu puts its creature onto the battlefield untapped instead of
    /// tapped (wrong, CR 702.49a).
    NinjutsuEntersUntapped,
    /// Ninjutsu puts its creature onto the battlefield without entering
    /// attacking (wrong, CR 702.49a).
    NinjutsuNotAttacking,
    /// Ninjutsu works from its owner's graveyard, not a hand (wrong, CR
    /// 702.49a).
    NinjutsuFromGraveyard,
    /// Freerunning drops its combat-damage condition, offering the alternative
    /// cost unconditionally (wrong, CR 702.173a).
    FreerunningConditionDropped,
    /// Prowl drops its combat-damage condition, offering the alternative cost
    /// unconditionally (wrong, CR 702.76a).
    ProwlConditionDropped,
    /// Printed annihilator N is not compiled into an attack trigger (wrong,
    /// CR 702.86a).
    AnnihilatorNotCompiled,
    /// Annihilator N always sacrifices 1 permanent instead of N (wrong,
    /// CR 702.86a).
    AnnihilatorCountOne,
    /// Granted annihilator N compiles to an inert row that never triggers
    /// (wrong, CR 702.86a, 702.86b).
    AnnihilatorGrantDropped,
    /// A retrace face compiles without `flag::RETRACE`, so it is never offered
    /// from its owner's graveyard (wrong, CR 702.81a).
    RetraceNotCompiled,
    /// Printed Start your engines! is not compiled into its 0-part static row,
    /// so SBAs never start a player's speed at 1 (wrong, CR 702.179a).
    StartEnginesNotCompiled,
    /// Max speed static condition compiles as unconditional, applying below
    /// speed 4 (wrong, CR 702.178a, 702.179e).
    MaxSpeedStaticGateDropped,
    /// A static with "during your turn" applies in every turn but its controller's (wrong, CR 611.3a).
    TurnStaticGateTurned,
    /// Max speed triggered ability drops its max-speed gate, triggering below
    /// speed 4 (wrong, CR 702.178a, 702.179e).
    MaxSpeedTriggerGateDropped,
    /// Max speed activated ability drops its ActCond::MaxSpeed gate, offering
    /// the ability below speed 4 (wrong, CR 702.178a-b, 702.179e).
    MaxSpeedActivationGateDropped,
    /// Boast activated ability drops its ActCond::Boast attacked-this-turn
    /// gate, offering the ability before the creature attacked (wrong, CR
    /// 702.142a).
    BoastAttackGateDropped,
    /// Embalm and eternalize drop sorcery timing so they may be activated any
    /// time (wrong, CR 702.128a, 702.129a).
    EmbalmAnyTime,
    /// Embalm and eternalize drop their self-exile cost so the card stays in
    /// the graveyard (wrong, CR 702.128a, 702.129a).
    EmbalmNoExile,
    /// The embalm token keeps the card's colours instead of being white (wrong,
    /// CR 702.128a, 707.9b).
    EmbalmColourKept,
    /// The eternalize token keeps the card's size instead of being 4/4 (wrong,
    /// CR 702.129a, 707.9b).
    EternalizeSizeKept,
    /// The embalm and eternalize token keeps the card's mana cost (wrong,
    /// CR 702.128a, 702.129a, 707.9b).
    EmbalmCostKept,
    /// The embalm that an effect gives a graveyard card, at its own mana cost, costs no mana (wrong, CR 702.128a).
    GrantedEmbalmCostFree,
    /// The written flashback that a static gives graveyard cards costs no mana (wrong, CR 702.34a, 118.9).
    GrantedFlashbackCostFree,
    /// Every card of the hand has the warp that a static gives some of them (wrong, CR 113.10).
    GrantedWarpOfAnyCard,
    /// A land with mayhem has no mayhem (wrong, CR 702.187c).
    MayhemLandDropped,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenario that
/// reads the card it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PartnerTextAsPartner,
        &["702.124f"],
        &["only-the-same-partner-text-pairs-two-real-commanders"],
    ),
    (
        M::PartnerWithSearchesAny,
        &["702.124j"],
        &["a-partner-with-card-entering-lets-a-target-player-search-for-the-named-card"],
    ),
    (
        M::PartnerWithAsPartner,
        &["702.124j"],
        &["a-partner-with-commander-pairs-only-with-the-card-it-names"],
    ),
    (
        M::PartnerDropped,
        &["702.124h"],
        &["two-real-partner-commanders-make-a-legal-hundred-card-deck"],
    ),
    (
        M::StartEnginesNotCompiled,
        &["702.179b"],
        &["a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger"],
    ),
    (
        M::StartEnginesNotCompiled,
        &["702.179f"],
        &["a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger"],
    ),
    (
        M::StartEnginesNotCompiled,
        &["702.179c"],
        &["a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger"],
    ),
    (
        M::AfterlifeTokenNoFlying,
        &["702.135a"],
        &["a-dying-afterlife-creature-leaves-flying-spirits"],
    ),
    (
        M::SoulshiftBoundOneOver,
        &["702.46a"],
        &["a-dying-soulshift-creature-returns-a-spirit-card"],
    ),
    (
        M::LivingWeaponAttachDropped,
        &["702.92", "702.92a"],
        &["a-living-weapon-equipment-attaches-to-its-germ"],
    ),
    (
        M::LivingWeaponAttachDropped,
        &["702.92a"],
        &["a-living-weapon-equipment-attaches-to-its-germ"],
    ),
    (
        M::PartnerWithAsPartner,
        &["702.124j"],
        &["a-partner-with-commander-pairs-only-with-the-card-it-names"],
    ),
    (
        M::PartnerDropped,
        &["702.124a", "702.124h"],
        &["two-real-partner-commanders-make-a-legal-hundred-card-deck"],
    ),
    (
        M::PartnerTextAsPartner,
        &["702.124f", "702.124i"],
        &["only-the-same-partner-text-pairs-two-real-commanders"],
    ),
    (
        M::BackgroundKindDropped,
        &["702.124k"],
        &["a-real-choose-a-background-commander-pairs-only-with-a-background"],
    ),
    (
        M::GiftToCaster,
        &["702.174d", "702.174e", "702.174f", "702.174h"],
        &[
            "a-real-gift-of-a-food-gives-the-chosen-player-a-food",
            "a-real-gift-of-a-card-makes-the-chosen-player-draw",
            "a-real-gift-of-a-tapped-fish-gives-the-chosen-player-a-tapped-fish",
            "a-real-gift-of-a-treasure-gives-the-chosen-player-a-treasure",
        ],
    ),
    (
        M::TypecyclingDraws,
        &["702.29e"],
        &["a-real-basic-landcycling-card-searches-for-a-basic-land"],
    ),
    (
        M::GivenCyclingIsTheGiversToo,
        &["702.29a"],
        &["a-real-land-card-in-the-hand-is-cycled-for-the-cost-it-was-given"],
    ),
    (
        M::GivenCyclingIsAPlainDiscard,
        &["702.29c"],
        &["a-real-card-cycled-by-a-given-ability-is-heard-as-cycled"],
    ),
    (
        M::BushidoBlocksOnly,
        &["702.45a"],
        &["a-real-bushido-creature-grows-when-it-becomes-blocked"],
    ),
    (
        M::BushidoOneShort,
        &["702.45a"],
        &[
            "a-real-bushido-creature-grows-when-it-becomes-blocked",
            "a-real-bushido-creature-grows-when-it-blocks",
        ],
    ),
    (
        M::BecomesBlockedEveryAttacker,
        &["509.3c"],
        &["a-real-becomes-blocked-creature-triggers-once-per-combat"],
    ),
    (
        M::UnearthNotMarked,
        &["702.84a"],
        &["a-real-unearth-card-returns-from-the-graveyard-for-one-turn"],
    ),
    (
        M::UnearthAnyTime,
        &["702.84a"],
        &["a-real-unearth-card-returns-from-the-graveyard-for-one-turn"],
    ),
    (
        M::UnearthAnyTime,
        &["702.84"],
        &["a-real-unearth-card-is-offered-only-at-sorcery-speed"],
    ),
    (
        M::UnearthNoHaste,
        &["702.84a"],
        &["a-real-unearth-card-returns-from-the-graveyard-for-one-turn"],
    ),
    (
        M::MadnessNotReplaced,
        &["702.35", "702.35a"],
        &[
            "a-real-madness-card-is-cast-for-its-madness-cost",
            "a-real-madness-card-not-cast-goes-to-the-graveyard",
        ],
    ),
    (
        M::ModularNotOptional,
        &["702.43a"],
        &["a-real-modular-creature-may-decline-to-move-its-counters"],
    ),
    (
        M::CascadeUncastToHand,
        &["702.85a"],
        &["a-real-cascade-card-not-cast-goes-to-the-bottom"],
    ),
    (
        M::CascadeAtMost,
        &["702.85", "702.85a"],
        &[
            "a-real-cascade-spell-casts-the-first-cheaper-card",
            "a-real-countered-cascade-spell-still-cascades-by-its-last-mana-value",
        ],
    ),
    (
        M::CascadeInstancesMerged,
        &["702.85c"],
        &["a-real-two-cascade-instances-trigger-separately"],
    ),
    (
        M::CascadeCastChooseMay,
        &["702.85a"],
        &["a-real-cascade-skips-cast-choice-without-legal-target"],
    ),
    (
        M::EvokeIfDropped,
        &["702.74a"],
        &["a-real-evoke-creature-cast-for-its-mana-cost-stays"],
    ),
    (
        M::EvokeSacrificerIsYou,
        &["702.74a"],
        &["an-evoked-creature-another-player-controls-is-sacrificed-by-that-player"],
    ),
    (
        M::EvokeTriggerDropped,
        &["702.74", "702.74a"],
        &["a-real-evoked-creature-is-sacrificed-after-its-enters-trigger"],
    ),
    (M::DashRiderDropped, &["702.109", "702.109a"], &["a-real-dashed-creature-has-haste-and-returns-to-hand-at-the-next-end-step"]),
    (M::BlitzRiderDropped, &["702.152", "702.152a"], &["a-real-blitzed-creature-is-sacrificed-at-the-next-end-step-and-draws-a-card"]),
    (M::BlitzDrawDropped, &["702.152a"], &["a-real-blitzed-creature-is-sacrificed-at-the-next-end-step-and-draws-a-card"]),
    (M::BuybackRiderDropped, &["702.27", "702.27a"], &["a-real-bought-back-spell-returns-to-its-owners-hand"]),
    (M::SquadMakesOne, &["702.157a"], &["a-real-squad-creature-paid-twice-makes-two-token-copies"]),
    (M::OffspringKeepsSize, &["702.175a"], &["a-real-offspring-creature-paid-makes-a-one-one-token-copy"]),
    (
        M::ScavengeAnyTime,
        &["702.97a"],
        &["a-real-scavenge-card-exiles-itself-to-add-counters"],
    ),
    (
        M::ScavengeOneCounter,
        &["702.97", "702.97a", "608.2h"],
        &["a-real-scavenge-card-exiles-itself-to-add-counters"],
    ),
    (
        M::ScavengeFromHand,
        &["702.97a", "113.6b"],
        &["a-real-scavenge-card-exiles-itself-to-add-counters"],
    ),
    (
        M::ScavengeNoExile,
        &["702.97a"],
        &["a-real-scavenge-card-exiles-itself-to-add-counters"],
    ),
    (
        M::EmbalmAnyTime,
        &["702.129a", "702.128a"],
        &[
            "an-eternalize-ability-is-not-offered-at-instant-speed",
            "a-real-wrapping-gives-embalm-only-as-a-sorcery-until-the-turn-ends",
        ],
    ),
    (
        M::EmbalmNoExile,
        &["702.128a"],
        &["a-real-embalm-card-exiles-itself-and-makes-a-white-zombie-copy"],
    ),
    (
        M::EmbalmColourKept,
        &["702.128a", "707.9b"],
        &["a-real-embalm-card-exiles-itself-and-makes-a-white-zombie-copy"],
    ),
    (
        M::EternalizeSizeKept,
        &["702.129a", "707.9b"],
        &["a-real-eternalized-card-makes-a-black-four-four-zombie-copy"],
    ),
    (
        M::GrantedFlashbackCostFree,
        &["702.34a"],
        &["a-real-lotus-gives-instant-and-sorcery-cards-flashback-and-lessons-one-for-one"],
    ),
    (
        M::GrantedWarpOfAnyCard,
        &["702.185a"],
        &["a-real-pilot-gives-artifact-and-red-creature-cards-in-hand-warp"],
    ),
    (
        M::MayhemLandDropped,
        &["702.187c"],
        &["a-real-land-with-mayhem-is-played-from-the-graveyard-the-turn-it-is-discarded"],
    ),
    (
        M::GrantedEmbalmCostFree,
        &["702.128a"],
        &[
            "a-real-wrapping-gives-a-dead-creature-embalm-at-its-own-cost",
            "a-real-wrapping-gives-embalm-that-no-one-can-answer-once-paid-and-that-goes-with-the-card",
        ],
    ),
    (
        M::EmbalmCostKept,
        &["702.128a", "707.9b"],
        &["a-real-embalm-card-exiles-itself-and-makes-a-white-zombie-copy"],
    ),
    (
        M::GraftMovesAll,
        &["702.58", "702.58a"],
        &["a-real-graft-creature-moves-a-counter-to-an-entering-creature"],
    ),
    (
        M::GraftNotOptional,
        &["702.58a"],
        &["a-real-graft-creature-moves-a-counter-to-an-entering-creature"],
    ),
    (
        M::GraftNoInterveningIf,
        &["702.58a"],
        &["a-real-graft-creature-moves-a-counter-to-an-entering-creature"],
    ),
    (
        M::WarpRiderDropped,
        &["702.185", "702.185a"],
        &["a-real-warped-creature-is-exiled-at-the-end-step-and-castable-next-turn"],
    ),
    (
        M::SpectacleUnconditional,
        &["702.137", "702.137a"],
        &["a-real-spectacle-spell-is-offered-only-after-an-opponent-loses-life"],
    ),
    (
        M::NinjutsuEntersUntapped,
        &["702.49", "702.49a"],
        &["a-real-ninjutsu-creature-enters-attacking-a-planeswalker-unblocked"],
    ),
    (
        M::NinjutsuNotAttacking,
        &["702.49", "702.49a"],
        &["a-real-ninjutsu-creature-enters-attacking-a-planeswalker-unblocked"],
    ),
    (
        M::NinjutsuFromGraveyard,
        &["702.49a"],
        &["a-real-ninjutsu-creature-enters-attacking-a-planeswalker-unblocked"],
    ),
    (
        M::FreerunningConditionDropped,
        &["702.173", "702.173a"],
        &[
            "a-real-freerunning-spell-is-offered-only-after-assassin-combat-damage",
            "a-real-freerunning-spell-is-enabled-by-commander-combat-damage",
        ],
    ),
    (
        M::ProwlConditionDropped,
        &["702.76a"],
        &["a-real-prowl-creature-enables-from-changeling-and-draws-when-paid"],
    ),
    (
        M::AnnihilatorNotCompiled,
        &["702.86", "702.86a"],
        &[
            "a-real-annihilator-creature-makes-the-defender-sacrifice-n",
            "a-real-annihilator-trigger-resolves-when-attacker-leaves",
        ],
    ),
    (
        M::AnnihilatorCountOne,
        &["702.86", "702.86a"],
        &["a-real-annihilator-creature-makes-the-defender-sacrifice-n"],
    ),
    (
        M::AnnihilatorGrantDropped,
        &["702.86a", "702.86b"],
        &["a-real-granted-annihilator-triggers-stacks-and-expires"],
    ),
    (
        M::RetraceNotCompiled,
        &["702.81", "702.81a"],
        &[
            "a-real-retrace-spell-casts-from-the-graveyard-by-discarding-a-land",
            "a-real-retrace-spell-countered-returns-to-the-graveyard",
        ],
    ),
    (
        M::StartEnginesNotCompiled,
        &["702.179", "702.179a", "702.179b", "702.179c", "702.179d", "702.179e", "702.179f"],
        &[
            "a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger",
            "a-real-max-speed-activates-on-battlefield-and-from-graveyard",
        ],
    ),
    (
        M::TurnStaticGateTurned,
        &["611.3a"],
        &[
            "a-real-ruler-is-destroyed-in-another-players-turn",
            "a-real-ruler-is-not-destroyed-in-its-controllers-turn",
        ],
    ),
    (
        M::MaxSpeedStaticGateDropped,
        &["702.178", "702.178a", "702.179e"],
        &["a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger"],
    ),
    (
        M::MaxSpeedStaticGateDropped,
        &["702.178"],
        &["a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger"],
    ),
    (
        M::MaxSpeedStaticGateDropped,
        &["702.178a"],
        &["a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger"],
    ),
    (
        M::MaxSpeedTriggerGateDropped,
        &["702.178", "702.178a", "702.179e"],
        &["a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger"],
    ),
    (
        M::MaxSpeedActivationGateDropped,
        &["702.178", "702.178a", "702.178b", "702.179e"],
        &["a-real-max-speed-activates-on-battlefield-and-from-graveyard"],
    ),
    (
        M::BoastAttackGateDropped,
        &["702.142", "702.142a"],
        &["a-real-boast-creature-activates-only-after-attacking-once-per-turn"],
    ),
    (
        M::BoastAttackGateDropped,
        &["702.142"],
        &["a-real-boast-creature-activates-only-after-attacking-once-per-turn"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AfterlifeTokenNoFlying, "gx-front::lower::mech"),
    (M::SoulshiftBoundOneOver, "gx-front::lower::mech"),
    (M::LivingWeaponAttachDropped, "gx-front::lower::mech"),
    (M::PartnerDropped, "gx-compile::layout::identity"),
    (M::PartnerTextAsPartner, "gx-compile::layout::identity"),
    (M::PartnerWithAsPartner, "gx-compile::layout::identity"),
    (M::PartnerWithSearchesAny, "gx-front::lower::cmdr"),
    (M::BackgroundKindDropped, "gx-compile::layout::identity"),
    (M::GiftToCaster, "gx-front::lower::filter"),
    (M::TypecyclingDraws, "gx-front::lower::cycling"),
    (M::GivenCyclingIsTheGiversToo, "gx-compile::cycling"),
    (M::GivenCyclingIsAPlainDiscard, "gx-compile::cycling"),
    (M::BushidoBlocksOnly, "gx-front::lower::mech::kw3::bushido"),
    (M::BushidoOneShort, "gx-front::lower::mech::kw3::bushido"),
    (M::BecomesBlockedEveryAttacker, "gx-compile::layout::blocked"),
    (M::UnearthNotMarked, "gx-compile::cycling::unearth"),
    (M::UnearthAnyTime, "gx-compile::cycling::unearth"),
    (M::UnearthNoHaste, "gx-compile::cycling::unearth"),
    (M::MadnessNotReplaced, "gx-compile::cycling::madness"),
    (M::ModularNotOptional, "gx-front::lower::mech::kw3::kw4::modular"),
    (M::CascadeUncastToHand, "gx-front::lower::mech::kw3::cascade"),
    (M::CascadeAtMost, "gx-front::lower::mech::kw3::cascade"),
    (M::CascadeInstancesMerged, "gx-front::lower::dedup"),
    (M::CascadeCastChooseMay, "gx-compile::routine::m1p_reveal"),
    (M::EvokeIfDropped, "gx-front::lower::mech::kw2::evoke"),
    (M::EvokeTriggerDropped, "gx-front::lower::mech::kw2::evoke"),
    (M::EvokeSacrificerIsYou, "gx-front::lower::mech::kw2::evoke"),
    (M::DashRiderDropped, "gx-front::lower::mech::kw2::dash"),
    (M::BlitzRiderDropped, "gx-front::lower::mech::kw2::dash"),
    (M::BlitzDrawDropped, "gx-front::lower::mech::kw2::dash"),
    (M::BuybackRiderDropped, "gx-front::lower::mech::kw2::buyback"),
    (M::SquadMakesOne, "gx-front::lower::mech::kw2::squad"),
    (M::OffspringKeepsSize, "gx-front::lower::mech::kw2::offspring"),
    (M::ScavengeAnyTime, "gx-front::lower::mech::kw3::scavenge"),
    (M::ScavengeOneCounter, "gx-front::lower::mech::kw3::scavenge"),
    (M::ScavengeFromHand, "gx-front::lower::mech::kw3::scavenge"),
    (M::ScavengeNoExile, "gx-front::lower::mech::kw3::scavenge"),
    (M::GraftMovesAll, "gx-front::lower::mech::kw3::graft"),
    (M::GraftNotOptional, "gx-front::lower::mech::kw3::graft"),
    (M::GraftNoInterveningIf, "gx-front::lower::mech::kw3::graft"),
    (M::WarpRiderDropped, "gx-front::lower::mech::kw2::dash"),
    (
        M::SpectacleUnconditional,
        "gx-front::lower::mech::kw2::spectacle",
    ),
    (M::NinjutsuEntersUntapped, "gx-compile::routine::m1p_combat"),
    (M::NinjutsuNotAttacking, "gx-compile::routine::m1p_combat"),
    (M::NinjutsuFromGraveyard, "gx-front::lower::mech::arms"),
    (
        M::FreerunningConditionDropped,
        "gx-front::lower::mech::kw2::freerunning",
    ),
    (
        M::ProwlConditionDropped,
        "gx-front::lower::mech::kw2::freerunning",
    ),
    (M::AnnihilatorNotCompiled, "gx-compile::mech::annihilator"),
    (M::AnnihilatorCountOne, "gx-compile::mech::annihilator"),
    (M::AnnihilatorGrantDropped, "gx-compile::layout::granted"),
    (M::RetraceNotCompiled, "gx-compile::casting"),
    (M::StartEnginesNotCompiled, "gx-compile::mech"),
    (M::MaxSpeedStaticGateDropped, "gx-compile::statics"),
    (M::TurnStaticGateTurned, "gx-compile::statics"),
    (M::MaxSpeedTriggerGateDropped, "gx-front::lower::statics"),
    (M::MaxSpeedActivationGateDropped, "gx-front::lower::statics"),
    (M::BoastAttackGateDropped, "gx-front::lower::ability"),
    (M::EmbalmAnyTime, "gx-front::lower::mech::kw3::embalm"),
    (M::EmbalmNoExile, "gx-front::lower::mech::kw3::embalm"),
    (M::EmbalmColourKept, "gx-front::lower::mech::kw3::embalm"),
    (M::EternalizeSizeKept, "gx-front::lower::mech::kw3::embalm"),
    (M::EmbalmCostKept, "gx-front::lower::mech::kw3::embalm"),
    (M::GrantedEmbalmCostFree, "gx-compile::cycling"),
    (M::GrantedFlashbackCostFree, "gx-compile::layout::granted"),
    (
        M::GrantedWarpOfAnyCard,
        "gx-front::lower::player_rule::permit",
    ),
    (M::MayhemLandDropped, "gx-compile::casting::yard"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AfterlifeTokenNoFlying => "afterlife-token-no-flying",
        M::SoulshiftBoundOneOver => "soulshift-bound-one-over",
        M::LivingWeaponAttachDropped => "living-weapon-attach-dropped",
        M::PartnerDropped => "partner-dropped",
        M::PartnerTextAsPartner => "partner-text-as-partner",
        M::PartnerWithAsPartner => "partner-with-as-partner",
        M::PartnerWithSearchesAny => "partner-with-search-any-card",
        M::BackgroundKindDropped => "background-kind-dropped",
        M::GiftToCaster => "gift-to-caster",
        M::TypecyclingDraws => "typecycling-draws",
        M::GivenCyclingIsTheGiversToo => "given-cycling-is-the-givers-too",
        M::GivenCyclingIsAPlainDiscard => "given-cycling-is-a-plain-discard",
        M::BushidoBlocksOnly => "bushido-blocks-only",
        M::BushidoOneShort => "bushido-one-short",
        M::BecomesBlockedEveryAttacker => "becomes-blocked-every-attacker",
        M::UnearthNotMarked => "unearth-not-marked",
        M::UnearthAnyTime => "unearth-any-time",
        M::UnearthNoHaste => "unearth-no-haste",
        M::MadnessNotReplaced => "madness-not-replaced",
        M::ModularNotOptional => "modular-not-optional",
        M::CascadeUncastToHand => "cascade-uncast-to-hand",
        M::CascadeAtMost => "cascade-at-most",
        M::CascadeInstancesMerged => "cascade-instances-merged",
        M::CascadeCastChooseMay => "cascade-cast-choose-may",
        M::EvokeIfDropped => "evoke-if-dropped",
        M::EvokeTriggerDropped => "evoke-trigger-dropped",
        M::EvokeSacrificerIsYou => "evoke-sacrificer-is-you",
        M::DashRiderDropped => "dash-rider-dropped",
        M::BlitzRiderDropped => "blitz-rider-dropped",
        M::BlitzDrawDropped => "blitz-draw-dropped",
        M::BuybackRiderDropped => "buyback-rider-dropped",
        M::SquadMakesOne => "squad-makes-one",
        M::OffspringKeepsSize => "offspring-keeps-size",
        M::ScavengeAnyTime => "scavenge-any-time",
        M::ScavengeOneCounter => "scavenge-one-counter",
        M::ScavengeFromHand => "scavenge-from-hand",
        M::ScavengeNoExile => "scavenge-no-exile",
        M::GraftMovesAll => "graft-moves-all",
        M::GraftNotOptional => "graft-not-optional",
        M::GraftNoInterveningIf => "graft-no-intervening-if",
        M::WarpRiderDropped => "warp-rider-dropped",
        M::SpectacleUnconditional => "spectacle-unconditional",
        M::NinjutsuEntersUntapped => "ninjutsu-enters-untapped",
        M::NinjutsuNotAttacking => "ninjutsu-not-attacking",
        M::NinjutsuFromGraveyard => "ninjutsu-works-from-graveyard",
        M::FreerunningConditionDropped => "freerunning-condition-dropped",
        M::ProwlConditionDropped => "prowl-condition-dropped",
        M::AnnihilatorNotCompiled => "annihilator-not-compiled",
        M::AnnihilatorCountOne => "annihilator-count-one",
        M::AnnihilatorGrantDropped => "annihilator-grant-dropped",
        M::RetraceNotCompiled => "retrace-not-compiled",
        M::StartEnginesNotCompiled => "start-engines-not-compiled",
        M::MaxSpeedStaticGateDropped => "max-speed-static-gate-dropped",
        M::TurnStaticGateTurned => "turn-static-gate-turned",
        M::MaxSpeedTriggerGateDropped => "max-speed-trigger-gate-dropped",
        M::MaxSpeedActivationGateDropped => "max-speed-activation-gate-dropped",
        M::BoastAttackGateDropped => "boast-attack-gate-dropped",
        M::EmbalmAnyTime => "embalm-any-time",
        M::EmbalmNoExile => "embalm-no-exile",
        M::EmbalmColourKept => "embalm-colour-kept",
        M::EternalizeSizeKept => "eternalize-size-kept",
        M::EmbalmCostKept => "embalm-cost-kept",
        M::GrantedEmbalmCostFree => "granted-embalm-cost-free",
        M::GrantedFlashbackCostFree => "granted-flashback-cost-free",
        M::GrantedWarpOfAnyCard => "granted-warp-of-any-card",
        M::MayhemLandDropped => "mayhem-land-dropped",
    }
}
