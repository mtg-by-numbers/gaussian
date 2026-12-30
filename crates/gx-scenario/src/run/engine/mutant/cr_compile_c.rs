//! `gx-scenario::run::engine::mutant::cr_compile_c`: lane C's wrong compiles, the wrong
//! engines that break the producer itself (docs/hld/16-scenarios.md, "Oracle
//! faces"). A variant is a one-line wrong branch in `gx-front` or
//! `gx-compile` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it). To add one: add the
//! variant to `group!`, a `toggle` arm, a `SCOPED` row (CR ids, the scenario
//! stems that must fail on it) and a `HOMES` row, and the toggle call site.

group! {
    CrCompileC;
    /// A Room's shared type line has no card types (wrong, CR 709.5a).
    RoomSharedLineTypesDropped,
    /// A token face with a basic land type gets no mana ability (wrong,
    /// CR 305.6).
    TokenBasicLandManaDropped,
    /// A basic land type's intrinsic mana ability counts as printed text for
    /// colour identity: a Forest has identity G (wrong, CR 903.4c).
    ReminderManaAbilityCounts,
    /// "Attacks with two or more creatures" fires on every attacker from the
    /// second on, not once for the declaration (wrong, CR 508.3d).
    AttacksWithCountsEveryAttacker,
    /// "Attacks with two or more creatures" fires on the first attacker: the
    /// count is dropped (wrong, CR 508.3d).
    AttacksWithIgnoresCount,
    /// "Whenever one or more [attackers] attack ... only once each turn" drops
    /// the once-each-turn mark and fires every declaration (wrong, CR 603.2h).
    AttacksWithDropsOnceEachTurn,
    /// "Whenever you attack" and "whenever another player attacks" hear any
    /// player's declaration (wrong, CR 508.1a, 508.3d).
    AttacksWithIgnoresPlayer,
    /// "Investigate once for each opponent who ..." makes one Clue however
    /// many opponents count (wrong, CR 701.16a).
    InvestigateCountedOnce,
    /// "Investigate once for each opponent who ..." makes a Clue even when no
    /// opponent counts (wrong, CR 701.16a).
    InvestigateCountedAtLeastOnce,
    /// The token faces of a branch are numbered `then` first, though the
    /// routine emits `otherwise` first, so the two arms make each other's
    /// token (wrong, CR 111.4).
    IfTokenFacesThenFirst,
    /// A branch's test overwrites the register of the count it tests, so a
    /// count bound once reads 0 or 1 from the second branch on (wrong, CR
    /// 608.2h), and so does the count of resolutions this turn (CR 603.7h).
    BoundCountClobbered,
    /// "If you're the monarch" as an intervening "if" is tested only when the
    /// event occurs, never again as the ability resolves (wrong, CR 608.2a).
    MonarchResolveCheckSkipped,
    /// "That player" for the controller of the creature that died is the
    /// trigger's own controller (wrong, CR 608.2h).
    EventSubjectControllerIsYou,
    /// "Target creature deals damage to each other creature and each
    /// opponent": the spell itself is the source, so the creature's lifelink
    /// never applies (wrong, CR 120.2, 120.3f).
    UnionDamageSourceIsSpell,
    /// "An opponent was dealt 7 or more damage this turn" tests more than 7:
    /// the comparison is strict (wrong, CR 120.3a).
    OpponentHistoryStrict,
    /// "An opponent was dealt N damage this turn" needs every opponent to
    /// pass, not one (wrong, CR 102.2).
    OpponentHistoryEvery,
    /// A split card's combined face has only its left half's card types (wrong,
    /// CR 709.4c).
    SplitTypesLeftOnly,
    /// A card's colour identity is its first face's alone: a back face's
    /// and an Adventure's colours are left out (wrong, CR 903.4d, 903.4e).
    IdentityFirstFaceOnly,
    /// A real card's "whenever you attack" is heard once per attacking
    /// creature, not once for the declaration (wrong, CR 508.3d).
    PlayerAttacksPerAttacker,
    /// A real card's "whenever you attack" hears any player's declaration
    /// (wrong, CR 508.3d).
    PlayerAttacksAnyPlayer,
    /// A real card's "if you attacked this turn" is dropped: the trigger and
    /// the branch hold with no attack (wrong, CR 603.4, 508.1).
    RaidConditionDropped,
    /// A real card's "doesn't untap during its controller's next untap step"
    /// marks nothing: the object untaps as usual (wrong, CR 502.3).
    UntapNextUnmarked,
    /// A real card's "your next untap step" is read as "its controller's": the
    /// lock follows the creature (wrong, CR 109.5, 502.3).
    YourUntapItsControllers,
    /// A real card's "tapped this way" count names nothing: the tap fills no
    /// set (wrong, CR 608.2c).
    TappedThisWayEmpty,
    /// A real card's "[objects] target player controls" drops the relation:
    /// every player's objects are acted on (wrong, CR 601.2c, 109.5).
    TargetPlayerRelationDropped,
    /// A real card's "[objects] that player controls" in a trigger drops the
    /// relation: every player's objects are acted on (wrong, CR 603.2, 109.5).
    EventPlayerRelationDropped,
    /// A real card's "[objects] defending player controls" drops the
    /// relation: every player's objects are acted on (wrong, CR 506.2).
    DefendingPlayerRelationDropped,
    /// A creature card with bestow lowers with the normal layout: it has no
    /// bestowed face, so it cannot be cast bestowed (wrong, CR 702.103a).
    BestowLowersAsNormal,
    /// The bestowed face keeps the card's types: the bestowed Aura spell and
    /// permanent stay creatures (wrong, CR 702.103b).
    BestowedFaceStaysCreature,
    /// "That creature's toughness" after a sacrifice is read after the move,
    /// of a creature no longer on the battlefield, not as it last existed
    /// there (wrong, CR 608.2h).
    SacrificedReadAfterMove,
    /// A real card's "untap up to N lands" offers only the chooser's own
    /// lands (wrong, CR 701.26b: any land may be chosen).
    ChosenUpToYoursOnly,
    /// A real card's "untap up to N lands" stops after one land (wrong, CR
    /// 701.26b).
    ChosenUpToOne,
    /// A real card's "untap up to N lands" offers untapped lands too (wrong, CR
    /// 701.26b, 608.2d).
    ChosenUpToOffersUntapped,
    /// A `*/N` card's counted power sets toughness to the count too, so the
    /// printed toughness is lost (wrong, CR 208.2a, 604.3).
    CdaPowerCountSetsToughness,
    /// A real card's "for each creature card milled this way" counts every
    /// card the mill took, whatever its type (wrong, CR 608.2c, 400.7j).
    MilledCountIgnoresFilter,
    /// A real card's "for each creature card put into a graveyard this way"
    /// counts a milled card a replacement exiled instead (wrong, CR 614.6,
    /// 608.2c).
    MilledCountAnyZone,
    /// "Milled this way" finds a card in a graveyard only, not one that was exiled
    /// instead (wrong, CR 701.17c).
    MilledFoundInGraveyardOnly,
    /// A real card's "a permanent card from among the cards milled this way"
    /// offers every permanent card in the graveyard, not only the milled ones
    /// (wrong, CR 608.2c).
    MilledChoiceAnyCard,
    /// A real card's "put all <subtype> cards milled this way into your hand"
    /// ignores the filter and moves every milled card (wrong, CR 608.2c, 400.7j).
    MilledMoveIgnoresFilter,
    /// A continuous effect naming `TargetBecame(i)` applies to `ctx.self`
    /// instead of the moved object's register `r{i}` (wrong, CR 400.7j).
    TargetBecameEffectUsesSource,
    /// `OwnerOf(SourceBecame)` returns `ctx.controller` instead of reading
    /// `OWNER` of `ctx.self` (wrong, CR 108.3, 400.7e).
    SourceBecameOwnerIsController,
    /// A real card's "you may put a card milled this way into your hand" reads
    /// as paid though the chooser took none (wrong, CR 118.12, 608.2c).
    ChosenPayAlwaysPaid,
    /// "Return that card" in a trigger of another object's move names the
    /// trigger's own source card, not the card the subject became (wrong,
    /// CR 400.7e, 603.6c).
    EventDestinationReadsSource,
    /// A real card's renown drops its "if it isn't renowned": a renowned
    /// creature gets counters on every hit (wrong, CR 702.112a, 603.4).
    RenownIfDropped,
    /// A real card's renown compiles to no designation: the creature gets its
    /// counters and never becomes renowned (wrong, CR 702.112b).
    RenownCompiledUndesignated,
    /// A real card's "attach this to a land of your choice" offers only the
    /// lands the chooser controls (wrong, CR 701.3a, 608.2d: any land is a host).
    ChooseHostChooserOnly,
    /// A player who moves an Aura may choose a permanent it cannot be attached
    /// to, and choosing it does nothing (wrong, CR 701.3a, 608.2d).
    ChooseHostOffersWhatItCannotEnchant,
    /// "Attach any number of Equipment to it" offers an Equipment that cannot be
    /// attached to that creature (wrong, CR 701.3a, 608.2d).
    AttachAnyOffersWhatCannotBeAttached,
    /// A returned card's register is not written by the return, so a delayed
    /// ability that holds what the target became finds the object it was
    /// before the exile (wrong, CR 400.7j).
    PutReturnLeavesTargetRegister,
    /// A card an effect exiled and did not return is held at once by a later
    /// delayed ability, which exiles it again (wrong, CR 603.7c).
    DelayedHoldsCardLeftInExile,
    /// A payment that moves "an enchantment" from the battlefield offers only
    /// the payer's own permanents (wrong, CR 118.12a: the text names no
    /// controller).
    PayMoveYoursOnly,
    /// A payment that moves one permanent from the battlefield offers every
    /// permanent, whatever the text names (wrong, CR 118.12a).
    PayMoveIgnoresFilter,
    /// A payment that sacrifices the object the ability names asks the
    /// ability's controller, not the player who pays (wrong, CR 118.12).
    PayObjectAsksController,
    /// A payment that sacrifices the object the ability names offers every
    /// permanent, not that object (wrong, CR 701.21a, 118.12).
    PayObjectOffersAny,
    /// An optional "blight N" is asked as a yes or no and then a pick, not one pick list
    /// with DONE (wrong, CR 701.68a, 608.2d).
    BlightAsksYesNo,
    /// An optional "blight N" picked from its list puts one counter whatever N (wrong,
    /// CR 701.68a).
    BlightPickOneCounter,
    /// A "blight N" that an effect tells is a cost, whose counters no effect puts (wrong, CR 701.68a, 614.16).
    ToldBlightIsACost,
    /// A real card's "attach any number of Equipment to it" attaches at most one
    /// (wrong, CR 701.3a, 608.2d).
    AttachAnyPicksOne,
    /// "For each of those tokens, you may attach an Equipment to it" asks for the first token
    /// alone (wrong, CR 701.3a, 608.2c).
    AttachEachAsksOnce,
    /// "You may attach an Equipment to it" is asked as a yes or no and then a pick, not one pick
    /// list with DONE (wrong, CR 701.3a, 608.2d).
    AttachMayAsksYesNo,
    /// A real card's "an opponent separates those cards into two piles" has the card's
    /// controller separate them (wrong, CR 700.3).
    PilesYouSeparate,
    /// A real card's two piles are not cut apart: the rest keeps the cards the separator
    /// picked, so an object is in both piles (wrong, CR 700.3a).
    PilesOverlap,
    /// A real card's "an opponent chooses one of those piles" has the card's controller
    /// choose the pile (wrong, CR 700.3).
    PilesYouChoose,
    /// The controller names the opponent who will choose a pile before the piles are made
    /// (wrong, CR 608.2c, 608.2d).
    PilesNameChooserFirst,
    /// Nobody else is asked for a pile when its chooser has left the game: one is taken
    /// (wrong, CR 800.4g).
    PileChoiceLostWithItsChooser,
    /// A real card's chosen pile is treated as one object: one card of it goes to the hand
    /// and the rest of the pile goes with the other pile (wrong, CR 700.3b).
    PileIsOneObject,
    /// The separator of a real card may not leave a pile empty (wrong, CR 700.3d).
    PileNeedsAnObject,
    /// The pile a real card has chosen of one opponent's two is chosen of every opponent's
    /// (wrong, CR 700.3).
    EachPileSwapsAll,
    /// A delayed trigger over the token its creating ability made holds
    /// nothing, so the token is never sacrificed (wrong, CR 603.7c).
    HeldCreatedEmpty,
    /// A delayed trigger over the card its Aura became holds nothing, so the
    /// card is never returned (wrong, CR 603.7c, 400.7).
    HeldSourceCardEmpty,
    /// A delayed trigger over "that creature" of its creating block pair holds its own
    /// source, so the creature across the block is never destroyed (wrong, CR 509.3d,
    /// 603.7c).
    HeldEventSubjectIsSource,
    /// A real card's "put a land card from your hand or graveyard onto the
    /// battlefield" offers the hand only (wrong, CR 608.2d, 400.3).
    ChooseHandOrGraveHandOnly,
    /// A real card's "put an Aura or Equipment card from your hand or graveyard
    /// onto the battlefield attached to this" puts it unattached (wrong, CR 303.4h).
    ChooseCardsAttachDropped,
    /// A real "that player may put a card from their hand onto the battlefield"
    /// makes the pick compulsory: no done is offered (wrong, CR 608.2d).
    ThatPlayerPickForced,
    /// A real "that player may put a card from their hand onto the battlefield"
    /// is offered the ability controller's hand, not that player's own (wrong, CR 608.2d, 109.5).
    ThatPlayerPickFromController,
    /// A real revealed-hand discard beside a second pick in one ability offers
    /// the opponent's lands too (wrong, CR 700.2).
    HandDiscardBesideAnotherPickDropsFilter,
    /// "Dealt damage to an opponent this turn" lowers as damage to "you"
    /// (wrong, CR 102.2, 120.3a).
    PlayerDamageOpponentAsYou,
    /// "Dealt combat damage to a player this turn" drops its combat limit and
    /// counts any damage (wrong, CR 510.2, 120.3a).
    PlayerDamageCombatDropped,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RoomSharedLineTypesDropped,
        &["709.5a"],
        &["a-real-room-that-enters-uncast-has-only-its-shared-type-line"],
    ),
    (
        M::ReminderManaAbilityCounts,
        &["903.4c"],
        &["a-basic-land-types-reminder-text-gives-no-identity"],
    ),
    (
        M::AttacksWithCountsEveryAttacker,
        &["508.3d"],
        &["attacking-with-three-creatures-triggers-two-or-more-once"],
    ),
    (
        M::AttacksWithIgnoresCount,
        &["508.3d"],
        &["attacking-with-one-creature-is-not-two-or-more"],
    ),
    (
        M::AttacksWithDropsOnceEachTurn,
        &["603.2h"],
        &["a-modified-attackers-trigger-fires-once-each-turn"],
    ),
    (
        M::AttacksWithIgnoresPlayer,
        &["508.3d"],
        &[
            "attacking-with-three-creatures-triggers-two-or-more-once",
            "another-player-attacking-with-two-creatures-draws-a-card",
            "another-player-attacking-you-with-one-of-two-draws-nothing",
        ],
    ),
    (
        M::InvestigateCountedOnce,
        &["701.16a", "701.34a"],
        &[
            "investigating-once-for-each-opponent-with-more-cards-makes-that-many-clues",
            "a-real-sorcery-proliferates-x-times-with-a-new-choice-each-time",
            "a-real-creature-shrunk-to-nothing-stays-until-the-last-proliferate",
            "a-real-creature-proliferates-once-for-each-card-creature-that-came-this-turn",
        ],
    ),
    (
        M::InvestigateCountedAtLeastOnce,
        &["701.16a", "701.34a"],
        &[
            "investigating-once-for-each-opponent-makes-no-clue-when-none-has-more",
            "a-real-sorcery-with-x-zero-does-not-proliferate",
        ],
    ),
    (
        M::IfTokenFacesThenFirst,
        &["111.4"],
        &["the-monarch-gets-the-angel-at-its-upkeep"],
    ),
    (
        M::BoundCountClobbered,
        &["603.7h"],
        &["two-triggers-from-one-event-count-their-resolutions-in-order"],
    ),
    (
        M::MonarchResolveCheckSkipped,
        &["608.2a"],
        &["losing-the-monarchy-before-resolution-does-nothing"],
    ),
    (
        M::EventSubjectControllerIsYou,
        &["608.2h"],
        &["a-dies-trigger-names-the-dying-creatures-controller-by-card"],
    ),
    (
        M::UnionDamageSourceIsSpell,
        &["608.2h"],
        &["a-target-creature-deals-damage-to-each-other-creature-and-opponent"],
    ),
    (
        M::OpponentHistoryStrict,
        &["120.3a"],
        &[
            "an-opponent-dealt-seven-damage-in-two-events-enables-the-play",
            "a-real-creature-stays-only-if-an-opponent-was-dealt-damage-this-turn",
        ],
    ),
    (
        M::OpponentHistoryEvery,
        &["120.3a"],
        &[
            "an-opponent-dealt-seven-damage-in-two-events-enables-the-play",
            "a-real-creature-stays-only-if-an-opponent-was-dealt-damage-this-turn",
        ],
    ),
    (
        M::TokenBasicLandManaDropped,
        &["305.6"],
        &["a-forest-creature-token-taps-for-green"],
    ),
    (
        M::SplitTypesLeftOnly,
        &["709.4c"],
        &["a-split-card-has-the-types-of-both-halves"],
    ),
    (
        M::IdentityFirstFaceOnly,
        &["903.4d", "903.4e"],
        &[
            "a-double-faced-cards-back-face-colour-joins-its-identity-in-a-deck",
            "an-adventurers-adventure-colour-joins-its-identity-in-a-deck",
        ],
    ),
    (
        M::PlayerAttacksPerAttacker,
        &["508.3d"],
        &["whenever-you-attack-on-a-real-card-triggers-once"],
    ),
    (
        M::PlayerAttacksAnyPlayer,
        &["508.3d"],
        &["whenever-you-attack-on-a-real-card-ignores-another-players-attack"],
    ),
    (
        M::RaidConditionDropped,
        &["603.4"],
        &["raid-on-a-real-card-makes-nothing-without-an-attack"],
    ),
    (
        M::UntapNextUnmarked,
        &["502.3"],
        &[
            "a-real-spell-keeps-its-targets-tapped-through-one-untap-step",
            "a-real-your-untap-lock-holds-for-the-activator-who-keeps-the-creature",
            "a-real-damage-trigger-keeps-the-damaged-creature-tapped",
            "a-real-spell-keeps-each-attacking-creature-tapped",
            "a-real-blocker-keeps-the-creature-it-blocked-tapped",
        ],
    ),
    (
        M::YourUntapItsControllers,
        &["502.3"],
        &[
            "a-real-your-untap-lock-spares-the-owner-who-gets-the-creature-back",
            "a-real-your-untap-lock-is-the-activators-when-the-source-is-taken-first",
            "a-real-your-untap-lock-holds-when-the-activator-takes-the-creature-again",
        ],
    ),
    (
        M::TappedThisWayEmpty,
        &["110.5c"],
        &["a-real-end-step-tap-counts-only-the-islands-it-tapped"],
    ),
    (
        M::TargetPlayerRelationDropped,
        &["601.2c"],
        &[
            "a-real-spell-returns-only-what-the-target-player-controls",
            "a-real-lasting-effect-reaches-only-what-the-target-player-controls",
        ],
    ),
    (
        M::EventPlayerRelationDropped,
        &["510.1a"],
        &["a-real-combat-damage-trigger-hits-only-what-the-damaged-player-controls"],
    ),
    (
        M::DefendingPlayerRelationDropped,
        &["506.2"],
        &["an-attack-trigger-reaches-only-what-the-defending-player-controls"],
    ),
    (
        M::BestowLowersAsNormal,
        &["702.103a"],
        &["a-real-bestow-card-cast-bestowed-is-an-aura-spell-that-enchants-a-creature"],
    ),
    (
        M::BestowedFaceStaysCreature,
        &["702.103b"],
        &["a-real-bestow-card-cast-bestowed-is-an-aura-spell-that-enchants-a-creature"],
    ),
    (
        M::SacrificedReadAfterMove,
        &["608.2h"],
        &[
            "a-real-spell-gains-the-sacrificed-creatures-toughness",
            "a-real-each-player-sacrifice-makes-a-token-of-their-total-power",
        ],
    ),
    (
        M::ChosenUpToYoursOnly,
        &["701.26b"],
        &["a-real-counterspell-untaps-lands-of-any-controller-the-caster-chooses"],
    ),
    (
        M::ChosenUpToOne,
        &["701.26b"],
        &["a-real-spell-untaps-no-more-lands-than-it-names"],
    ),
    (
        M::ChosenUpToOffersUntapped,
        &["701.26b"],
        &["a-real-untap-up-to-spell-skips-choice-when-no-land-is-tapped"],
    ),
    (
        M::MilledChoiceAnyCard,
        &["701.17a"],
        &["a-real-spell-offers-only-the-cards-it-milled"],
    ),
    (
        M::MilledMoveIgnoresFilter,
        &["701.17a"],
        &["a-real-mill-returns-only-matching-milled-cards"],
    ),
    (
        M::MilledCountAnyZone,
        &["614.6"],
        &["a-milled-card-exiled-instead-is-not-counted-as-put-into-a-graveyard"],
    ),
    (
        M::MilledFoundInGraveyardOnly,
        &["701.17c"],
        &[
            "a-real-mill-returns-its-cards-from-exile-too",
            "a-real-mill-counts-the-creature-cards-that-were-exiled-instead",
            "a-real-greatest-mana-value-counts-a-milled-card-that-was-exiled-instead",
        ],
    ),
    (
        M::MilledCountIgnoresFilter,
        &["701.17a"],
        &[
            "a-real-mill-counts-only-the-creature-cards-it-took",
            "a-real-mill-that-took-no-creature-card-gains-nothing",
        ],
    ),
    (
        M::CdaPowerCountSetsToughness,
        &["604.3a"],
        &["a-counted-power-cda-keeps-the-printed-toughness"],
    ),
    (
        M::TargetBecameEffectUsesSource,
        &["400.7j"],
        &[
            "a-returned-permanent-gains-a-keyword-from-the-same-effect",
            "a-real-upkeep-payment-returns-a-creature-that-gains-haste",
        ],
    ),
    (
        M::SourceBecameOwnerIsController,
        &["400.7e"],
        &["a-granted-dies-trigger-returns-the-card-under-its-owners-control"],
    ),
    (
        M::ChosenPayAlwaysPaid,
        &["118.12"],
        &["a-real-mill-payment-declined-gets-a-counter"],
    ),
    (
        M::EventDestinationReadsSource,
        &["400.7e"],
        &[
            "an-enchanted-creature-that-died-returns-under-the-auras-controller",
            "a-real-creature-takes-each-nontoken-permanent-an-opponent-sacrifices",
            "a-real-artifact-exiles-what-its-controller-sacrifices-and-gives-it-back",
            "a-real-creature-exiles-what-you-sacrifice-and-grows-for-a-token-alone",
            "a-real-equipment-takes-a-sacrificed-permanent-unless-its-player-pays-life",
            "a-real-enchantment-returns-a-land-destroyed-by-an-opponent",
        ],
    ),
    (
        M::RenownIfDropped,
        &["702.112a"],
        &["a-real-renown-creature-is-renowned-after-its-first-hit-only"],
    ),
    (
        M::RenownCompiledUndesignated,
        &["702.112b"],
        &["a-real-renown-creature-is-renowned-after-its-first-hit-only"],
    ),
    (
        M::AttachAnyPicksOne,
        &["701.3"],
        &["a-real-spell-attaches-any-number-of-equipment-to-the-creature-you-choose"],
    ),
    (
        M::AttachEachAsksOnce,
        &["701.3"],
        &["each-token-is-offered-an-equipment-of-its-own"],
    ),
    (
        M::AttachMayAsksYesNo,
        &["701.3"],
        &["you-may-attach-one-equipment-of-yours-to-the-target"],
    ),
    (
        M::PilesYouSeparate,
        &["700.3"],
        &["a-real-spell-reveals-five-cards-and-an-opponent-separates-them-into-two-piles"],
    ),
    (
        M::PilesYouChoose,
        &["700.3"],
        &[
            "an-opponent-chooses-the-pile-the-controller-separated",
            "the-player-a-card-names-chooses-which-pile-of-creatures-is-destroyed",
        ],
    ),
    (
        M::PilesNameChooserFirst,
        &["700.3"],
        &[
            "the-opponent-who-chooses-a-pile-is-named-after-the-piles-are-made",
            "the-opponent-who-chooses-a-graveyard-pile-is-named-after-the-piles-are-made",
        ],
    ),
    (
        M::PileChoiceLostWithItsChooser,
        &["800.4g"],
        &[
            "a-pile-choice-passes-to-another-opponent-when-the-chooser-leaves",
            "a-graveyard-pile-choice-passes-to-the-last-opponent-when-the-chooser-leaves",
        ],
    ),
    (
        M::PileIsOneObject,
        &["700.3b"],
        &[
            "a-chosen-pile-moves-as-its-cards-not-as-one-object",
            "every-creature-of-the-chosen-pile-is-destroyed-not-one-of-them",
        ],
    ),
    (
        M::PilesOverlap,
        &["700.3a"],
        &[
            "every-revealed-card-is-in-exactly-one-pile-the-controller-did-not-take",
            "a-graveyard-card-is-in-exactly-one-pile-exiled-or-returned",
        ],
    ),
    (
        M::PileNeedsAnObject,
        &["700.3d"],
        &["an-opponent-who-picks-no-card-leaves-one-pile-empty-and-the-other-whole"],
    ),
    (
        M::EachPileSwapsAll,
        &["700.3"],
        &["a-real-pile-is-chosen-of-each-opponent-after-all-have-separated"],
    ),
    (
        M::HeldCreatedEmpty,
        &["603.7c"],
        &[
            "a-real-populate-token-is-sacrificed-at-the-next-end-step",
            "a-real-pair-of-lands-put-from-the-library-is-sacrificed-at-your-next-end-step",
            "a-real-pair-of-land-reveals-waits-for-two-end-step-sacrifices",
        ],
    ),
    (
        M::HeldEventSubjectIsSource,
        &["509.3d"],
        &[
            "a-blocked-attacker-destroys-its-blocker-at-end-of-combat",
            "a-blocking-creature-destroys-its-attacker-at-end-of-combat",
            "a-blocked-attacker-is-destroyed-at-end-of-combat-after-its-blocker-left",
        ],
    ),
    (
        M::HeldSourceCardEmpty,
        &["603.7c"],
        &["a-real-aura-whose-host-died-returns-at-the-next-end-step"],
    ),
    (
        M::ChooseHandOrGraveHandOnly,
        &["608.2d"],
        &["a-real-trigger-puts-a-land-from-hand-or-graveyard-in-one-pick"],
    ),
    (
        M::ChooseCardsAttachDropped,
        &["608.2d"],
        &["a-real-trigger-puts-an-equipment-from-hand-or-graveyard-on-attached"],
    ),
    (
        M::ThatPlayerPickForced,
        &["608.2d"],
        &["a-real-that-player-may-put-from-their-hand-is-one-pick-list"],
    ),
    (
        M::ThatPlayerPickFromController,
        &["608.2d"],
        &["a-real-that-player-may-put-from-their-hand-is-one-pick-list"],
    ),
    (
        M::HandDiscardBesideAnotherPickDropsFilter,
        &["700.2"],
        &["a-real-revealed-hand-discard-and-own-hand-exile-are-two-pick-lists"],
    ),
    (
        M::ChooseHostChooserOnly,
        &["701.3"],
        &["a-real-aura-moves-to-a-land-another-player-controls"],
    ),
    (
        M::ChooseHostOffersWhatItCannotEnchant,
        &["701.3"],
        &["a-real-aura-is-not-moved-to-a-creature-it-cannot-enchant"],
    ),
    (
        M::AttachAnyOffersWhatCannotBeAttached,
        &["701.3"],
        &[
            "a-real-equipment-that-cannot-be-attached-is-no-choice",
            "a-real-equipment-that-is-a-creature-is-no-choice-to-attach",
        ],
    ),
    (
        M::PutReturnLeavesTargetRegister,
        &["400.7j"],
        &["the-returned-permanent-is-the-one-exiled-at-the-next-end-step"],
    ),
    (
        M::DelayedHoldsCardLeftInExile,
        &["603.7c"],
        &["a-real-exile-of-a-melded-permanent-that-comes-back-is-exiled-again-as-both-cards"],
    ),
    (
        M::PayMoveYoursOnly,
        &["118.12a"],
        &["an-unless-cost-may-return-an-opponents-permanent"],
    ),
    (
        M::PayMoveIgnoresFilter,
        &["118.12a"],
        &["an-unless-cost-naming-your-permanent-offers-no-rivals"],
    ),
    (
        M::PayObjectAsksController,
        &["118.12"],
        &["a-real-end-step-trigger-makes-the-controller-sacrifice-the-target-or-take-damage"],
    ),
    (
        M::PayObjectOffersAny,
        &["701.21a"],
        &["a-real-end-step-trigger-makes-the-controller-sacrifice-the-target-or-take-damage"],
    ),
    (
        M::BlightAsksYesNo,
        &["701.68a"],
        &[
            "a-real-optional-blight-or-lose-life-is-one-pick-with-done",
            "a-real-optional-blight-declined-takes-the-consequence",
        ],
    ),
    (
        M::BlightPickOneCounter,
        &["701.68a"],
        &["a-real-optional-blight-or-lose-life-is-one-pick-with-done"],
    ),
    (
        M::ToldBlightIsACost,
        &["701.68a"],
        &["a-real-attack-trigger-that-blights-has-its-counter-doubled-as-an-effects"],
    ),
    (M::PlayerDamageOpponentAsYou, &["120.3a"], &["a-real-end-step-trigger-grows-only-a-creature-that-dealt-damage-to-an-opponent"]),
    (M::PlayerDamageCombatDropped, &["510.2"], &["a-real-trigger-sacrifices-only-a-creature-that-dealt-combat-damage-to-you"]),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RoomSharedLineTypesDropped, "gx-compile::layout::faces"),
    (M::ReminderManaAbilityCounts, "gx-compile::layout"),
    (M::AttacksWithCountsEveryAttacker, "gx-compile::layout"),
    (M::AttacksWithIgnoresCount, "gx-compile::layout"),
    (M::AttacksWithDropsOnceEachTurn, "gx-compile::layout"),
    (M::AttacksWithIgnoresPlayer, "gx-compile::layout"),
    (M::InvestigateCountedOnce, "gx-compile::routine::repeat"),
    (M::InvestigateCountedAtLeastOnce, "gx-compile::routine::repeat"),
    (M::IfTokenFacesThenFirst, "gx-compile::walk"),
    (M::BoundCountClobbered, "gx-compile::routine::flow"),
    (M::MonarchResolveCheckSkipped, "gx-compile::routine::flow"),
    (M::EventSubjectControllerIsYou, "gx-front::lower::filter"),
    (M::UnionDamageSourceIsSpell, "gx-front::lower::ability::unions"),
    (M::OpponentHistoryStrict, "gx-compile::routine::m1p_history"),
    (M::OpponentHistoryEvery, "gx-compile::routine::m1p_history"),
    (M::TokenBasicLandManaDropped, "gx-front::lower::tokens"),
    (M::SplitTypesLeftOnly, "gx-front::lower::split"),
    (M::IdentityFirstFaceOnly, "gx-compile::layout"),
    (M::PlayerAttacksPerAttacker, "gx-front::lower::lanes::m1p_raid"),
    (M::PlayerAttacksAnyPlayer, "gx-front::lower::lanes::m1p_raid"),
    (M::RaidConditionDropped, "gx-compile::routine::m1p_raid"),
    (M::UntapNextUnmarked, "gx-compile::routine::untap_next"),
    (M::YourUntapItsControllers, "gx-compile::routine::untap_next"),
    (M::TappedThisWayEmpty, "gx-compile::routine::each_obj"),
    (M::TargetPlayerRelationDropped, "gx-compile::routine::guards"),
    (M::EventPlayerRelationDropped, "gx-compile::routine::guards"),
    (M::DefendingPlayerRelationDropped, "gx-compile::routine::guards"),
    (M::BestowLowersAsNormal, "gx-front::lower::mech::kw3::bestow"),
    (M::BestowedFaceStaysCreature, "gx-compile::bestow"),
    (M::SacrificedReadAfterMove, "gx-compile::routine::sacrifice"),
    (M::ChosenUpToYoursOnly, "gx-compile::routine::chosen"),
    (M::ChosenUpToOne, "gx-compile::routine::chosen"),
    (M::ChosenUpToOffersUntapped, "gx-compile::routine::chosen"),
    (M::CdaPowerCountSetsToughness, "gx-compile::cda"),
    (M::MilledCountIgnoresFilter, "gx-compile::routine::mill_this_way"),
    (M::MilledCountAnyZone, "gx-front::lower::arrived"),
    (M::MilledFoundInGraveyardOnly, "gx-compile::routine::mill_this_way"),
    (M::MilledChoiceAnyCard, "gx-compile::routine::put_from_hand"),
    (M::MilledMoveIgnoresFilter, "gx-compile::routine::mill_this_way"),
    (M::TargetBecameEffectUsesSource, "gx-compile::effects"),
    (M::SourceBecameOwnerIsController, "gx-compile::routine::value"),
    (M::ChosenPayAlwaysPaid, "gx-compile::routine::pay_chosen"),
    (M::EventDestinationReadsSource, "gx-front::lower::lanes::m1_l19"),
    (M::RenownIfDropped, "gx-front::lower::mech::renown"),
    (M::RenownCompiledUndesignated, "gx-compile::routine::renowned"),
    (M::ChooseHostChooserOnly, "gx-compile::routine::attach"),
    (M::ChooseHostOffersWhatItCannotEnchant, "gx-compile::routine::attach"),
    (M::AttachAnyOffersWhatCannotBeAttached, "gx-compile::routine::attach"),
    (M::PutReturnLeavesTargetRegister, "gx-compile::routine::library"),
    (M::DelayedHoldsCardLeftInExile, "gx-compile::routine::library"),
    (M::PayMoveYoursOnly, "gx-compile::routine::pay_chosen"),
    (M::PayMoveIgnoresFilter, "gx-compile::routine::pay_chosen"),
    (M::PayObjectAsksController, "gx-compile::routine::pay_object"),
    (M::PayObjectOffersAny, "gx-compile::routine::pay_object"),
    (M::BlightAsksYesNo, "gx-compile::routine::pay_chosen"),
    (M::BlightPickOneCounter, "gx-compile::routine::pay_chosen"),
    (M::AttachAnyPicksOne, "gx-compile::routine::attach"),
    (M::AttachEachAsksOnce, "gx-compile::routine::attach"),
    (M::AttachMayAsksYesNo, "gx-compile::routine::attach"),
    (M::PilesYouSeparate, "gx-compile::routine::pick"),
    (M::PilesOverlap, "gx-compile::routine::pick"),
    (M::PilesYouChoose, "gx-compile::routine::pile"),
    (M::PilesNameChooserFirst, "gx-front::lower::lanes::pick_set"),
    (M::PileChoiceLostWithItsChooser, "gx-compile::routine::pile"),
    (M::PileIsOneObject, "gx-compile::routine::pile"),
    (M::PileNeedsAnObject, "gx-compile::routine::pick"),
    (M::EachPileSwapsAll, "gx-compile::routine::pile"),
    (M::HeldCreatedEmpty, "gx-compile::routine::delayed_trigger"),
    (M::HeldSourceCardEmpty, "gx-compile::routine::delayed_trigger"),
    (M::HeldEventSubjectIsSource, "gx-compile::routine::delayed_trigger"),
    (M::ChooseHandOrGraveHandOnly, "gx-compile::routine::put_from_hand"),
    (M::ChooseCardsAttachDropped, "gx-compile::routine::put_from_hand"),
    (M::ThatPlayerPickForced, "gx-front::lower::flow"),
    (M::ThatPlayerPickFromController, "gx-front::lower::lanes::m1_t15"),
    (
        M::HandDiscardBesideAnotherPickDropsFilter,
        "gx-front::lower::lanes::hand_discard",
    ),
    (M::PlayerDamageOpponentAsYou, "gx-front::lower::history::object"),
    (M::PlayerDamageCombatDropped, "gx-front::lower::history::object"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::RoomSharedLineTypesDropped => "room-shared-line-types-dropped",
        M::ReminderManaAbilityCounts => "reminder-mana-ability-counts",
        M::AttacksWithCountsEveryAttacker => "attacks-with-counts-every-attacker",
        M::AttacksWithIgnoresCount => "attacks-with-ignores-count",
        M::AttacksWithDropsOnceEachTurn => "attacks-with-drops-once-each-turn",
        M::AttacksWithIgnoresPlayer => "attacks-with-ignores-player",
        M::InvestigateCountedOnce => "investigate-counted-once",
        M::InvestigateCountedAtLeastOnce => "investigate-counted-at-least-once",
        M::IfTokenFacesThenFirst => "if-token-faces-then-first",
        M::BoundCountClobbered => "bound-count-clobbered",
        M::MonarchResolveCheckSkipped => "monarch-resolve-check-skipped",
        M::EventSubjectControllerIsYou => "event-subject-controller-is-you",
        M::UnionDamageSourceIsSpell => "damage-union-source-is-spell",
        M::OpponentHistoryStrict => "opponent-history-strict",
        M::OpponentHistoryEvery => "opponent-history-every",
        M::TokenBasicLandManaDropped => "token-basic-land-mana-dropped",
        M::SplitTypesLeftOnly => "split-types-left-only",
        M::IdentityFirstFaceOnly => "identity-first-face-only",
        M::PlayerAttacksPerAttacker => "player-attacks-per-attacker",
        M::PlayerAttacksAnyPlayer => "player-attacks-any-player",
        M::RaidConditionDropped => "raid-condition-dropped",
        M::UntapNextUnmarked => "untap-next-unmarked",
        M::YourUntapItsControllers => "your-untap-its-controllers",
        M::TappedThisWayEmpty => "tapped-this-way-empty",
        M::TargetPlayerRelationDropped => "target-player-relation-dropped",
        M::EventPlayerRelationDropped => "event-player-relation-dropped",
        M::DefendingPlayerRelationDropped => "defending-player-relation-dropped",
        M::BestowLowersAsNormal => "bestow-lowers-as-normal",
        M::BestowedFaceStaysCreature => "bestowed-face-stays-creature",
        M::SacrificedReadAfterMove => "sacrificed-read-after-move",
        M::ChosenUpToYoursOnly => "chosen-up-to-yours-only",
        M::ChosenUpToOne => "chosen-up-to-one",
        M::ChosenUpToOffersUntapped => "chosen-up-to-offers-untapped",
        M::CdaPowerCountSetsToughness => "cda-power-count-sets-toughness",
        M::MilledCountIgnoresFilter => "milled-count-ignores-filter",
        M::MilledCountAnyZone => "milled-count-any-zone",
        M::MilledFoundInGraveyardOnly => "milled-found-in-graveyard-only",
        M::MilledChoiceAnyCard => "milled-choice-any-card",
        M::MilledMoveIgnoresFilter => "milled-move-ignores-filter",
        M::TargetBecameEffectUsesSource => "target-became-effect-uses-source",
        M::SourceBecameOwnerIsController => "source-became-owner-is-controller",
        M::ChosenPayAlwaysPaid => "chosen-pay-always-paid",
        M::EventDestinationReadsSource => "event-destination-reads-source",
        M::RenownIfDropped => "renown-if-dropped",
        M::RenownCompiledUndesignated => "renown-compiled-undesignated",
        M::ChooseHostChooserOnly => "choose-host-chooser-only",
        M::ChooseHostOffersWhatItCannotEnchant => "choose-host-offers-what-it-cannot-enchant",
        M::AttachAnyOffersWhatCannotBeAttached => "attach-any-offers-what-cannot-be-attached",
        M::PutReturnLeavesTargetRegister => "put-return-leaves-target-register",
        M::DelayedHoldsCardLeftInExile => "delayed-holds-card-left-in-exile",
        M::PayMoveYoursOnly => "pay-move-yours-only",
        M::PayMoveIgnoresFilter => "pay-move-ignores-filter",
        M::PayObjectAsksController => "pay-object-asks-controller",
        M::PayObjectOffersAny => "pay-object-offers-any",
        M::BlightAsksYesNo => "blight-asks-yes-no",
        M::BlightPickOneCounter => "blight-pick-one-counter",
        M::ToldBlightIsACost => "told-blight-is-a-cost",
        M::AttachAnyPicksOne => "attach-any-picks-one",
        M::AttachEachAsksOnce => "attach-each-asks-once",
        M::AttachMayAsksYesNo => "attach-may-asks-yes-no",
        M::PilesYouSeparate => "piles-you-separate",
        M::PilesOverlap => "piles-overlap",
        M::PilesYouChoose => "piles-you-choose",
        M::PilesNameChooserFirst => "piles-name-chooser-first",
        M::PileChoiceLostWithItsChooser => "pile-choice-lost-with-its-chooser",
        M::PileIsOneObject => "pile-is-one-object",
        M::PileNeedsAnObject => "pile-needs-an-object",
        M::EachPileSwapsAll => "each-pile-swaps-all",
        M::HeldCreatedEmpty => "held-created-empty",
        M::HeldSourceCardEmpty => "held-source-card-empty",
        M::HeldEventSubjectIsSource => "held-event-subject-is-source",
        M::ChooseHandOrGraveHandOnly => "choose-hand-or-grave-hand-only",
        M::ChooseCardsAttachDropped => "choose-cards-attach-dropped",
        M::ThatPlayerPickForced => "that-player-pick-forced",
        M::ThatPlayerPickFromController => "that-player-pick-from-controller",
        M::HandDiscardBesideAnotherPickDropsFilter => "hand-discard-drops-filter",
        M::PlayerDamageOpponentAsYou => "player-damage-opponent-as-you",
        M::PlayerDamageCombatDropped => "player-damage-combat-dropped",
    }
}
