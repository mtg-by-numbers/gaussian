//! `gx-scenario::run::engine::mutant::cr_compile_b`: lane B's wrong compiles, the wrong
//! engines that break the producer itself (docs/hld/16-scenarios.md, "Oracle
//! faces"). A variant is a one-line wrong branch in `gx-front` or
//! `gx-compile` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it). To add one: add the
//! variant to `group!`, a `toggle` arm, a `SCOPED` row (CR ids, the scenario
//! stems that must fail on it) and a `HOMES` row, and the toggle call site.

group! {
    CrCompileB;
    /// An "if ..., X instead" self-replacement is compiled as its base effect
    /// alone: the `then` branch is replaced by the `otherwise` one (CR 616.1a).
    InsteadBranchDropped,
    /// A counted-size characteristic-defining ability is lowered as a layer 7c
    /// modifier instead of the layer 7a set (CR 604.3a, 613.4a).
    CdaSizeAsModifier,
    /// An anchored trigger tests the other word's index than its own anchor,
    /// so the unchosen word's ability functions (CR 614.12c).
    AnchorTestsOtherWord,
    /// "For each other" of the objects like the event's own that entered counts the event's own
    /// (wrong, CR 608.2h).
    OthersCountTheObjectItself,
    /// "A face-down creature entered" counts a face-up one (wrong, CR 708.3).
    FaceDownEntryNotAsked,
    /// "`n`th from the top of its owner's library" puts the card on top,
    /// whatever `n` and the size of the library (wrong, CR 401.7).
    LibraryFromTopIsTop,
    /// A trigger of the source's own move to exile looks for the card it
    /// became in the graveyard, so it finds nothing (wrong, CR 400.7e).
    SourceBecameReadsGraveyardOnly,
    /// A set shuffled into a library shuffles once per card, so an empty set
    /// shuffles nothing (wrong, CR 701.24d).
    ShuffledSetShufflesPerCard,
    /// Deferred shuffles queued inside a simultaneous batch are dropped at
    /// `BATCH_CLOSE`, leaving the library unshuffled (wrong, CR 701.24a).
    BatchedShuffleDropped,
    /// A static "if this would be destroyed, regenerate it" is dropped, so the
    /// permanent is destroyed (wrong, CR 701.19b).
    RegenerateSelfDropped,
    /// A static "prevent `n` of that damage" drops its amount, so all of
    /// each damage event is prevented (wrong, CR 615.10).
    PreventAmountDropped,
    /// A static "prevent `n` of that damage" drops its source clause, so
    /// damage from every source is prevented (wrong, CR 609.7, 615.10).
    PreventAmountSourceDropped,
    /// A created prevention's rider "you gain life equal to the damage
    /// prevented this way" is dropped, so the damage is prevented and nothing
    /// is gained (wrong, CR 615.5).
    PreventRiderDropped,
    /// "Unless its controller pays" asks the ability's controller instead
    /// of the named player, so the other player never pays (wrong, CR
    /// 118.12a).
    PayOtherPlayerIsYou,
    /// "You may move target [object]. If you do, [effect]" lowers the effect
    /// beside the optional move and not inside it, so declining the move
    /// still does the effect (wrong, CR 608.2c, 608.2d; its scenario cites 601.2c).
    MayMoveEffectAlways,
    /// What hangs on a card put onto the battlefield or into a library happens whether one was put
    /// or not (wrong, CR 118.12).
    PutCardArmAlways,
    /// It asks where the card went, not whether it was put: one exiled instead counts for nothing
    /// (wrong, CR 118.11).
    PutCardMustArrive,
    /// What hangs on it never happens (wrong, CR 118.12).
    PutCardArmNever,
    /// "To the command zone" is to its owner's hand (wrong, CR 408.1).
    CommandZoneIsHand,
    /// A set put on the bottom in a random order goes on top (wrong, CR 401.4).
    RandomBottomIsTop,
    /// "The colour of your choice" always takes the first colour, white,
    /// without asking (wrong, CR 608.2d, 105.1).
    ChosenColourIsWhite,
    /// A granted "protection from a colour" grants the keyword with no
    /// colour, so it protects from nothing (wrong, CR 702.16a, 613.1f).
    GrantedProtectionColourless,
    /// An ability that works from its owner's graveyard is compiled as a hand
    /// ability, so it is offered from the hand and not from the graveyard
    /// (wrong, CR 113.6b).
    YardAbilityFromHand,
    /// A static that works from its owner's graveyard is compiled as an
    /// ordinary one, so it works from the battlefield alone and a card in the
    /// graveyard grants nothing (wrong, CR 113.6b, 604.2).
    YardStaticOnBattlefield,
    /// A graveyard-scoped entry grant is compiled with no grant row, so a card
    /// in the graveyard adds no counters (wrong, CR 113.6b, 614.1c).
    YardEnterGrantDropped,
    /// A compiled enter-copy condition is dropped, so its exceptions hold
    /// whatever the copy was (wrong, CR 702.128a, 707.9b).
    EnterCopyConditionDropped,
    /// Cards a player chooses from their own graveyard are chosen from their
    /// hand instead (wrong, CR 608.2d, 400.3).
    ChosenCardsFromHand,
    /// A choice of `n` cards from a hand or graveyard takes one card,
    /// whatever `n` (wrong, CR 608.2d).
    ChosenCardsCountOne,
    /// "Create a token, then attach this Equipment to it" creates the token
    /// and attaches nothing (wrong, CR 701.3).
    CreatedTokenAttachDropped,
    /// "Greater than your starting life total" is read as "greater than or
    /// equal to", so the bonus is on at the starting total (wrong, CR 611.3a,
    /// 119.1).
    StrictStartLifeReadsAtLeast,
    /// "The cards you've drawn this turn" reads every seat's draws summed,
    /// not the named player's own (wrong, CR 121.2).
    DrawHistoryEverySeat,
    /// "A permanent you controlled left the battlefield this turn" reads
    /// every seat's departures summed, not the controller's own (wrong, CR
    /// 701.8a: an opponent's destroyed permanent counts).
    LeftHistoryEverySeat,
    /// A damage multiplier over any permanent or player narrows its affected
    /// filter to opponents, and an any-source multiplier narrows its source
    /// filter to your sources (wrong, CR 614.1a).
    DamageMultiplyRecipientsRestricted,
    /// Several chosen cards put into a library skip the owner's order choice
    /// and stay in slot order (wrong, CR 401.4).
    ChosenLibraryNoOrder,
    /// Cards chosen to be shuffled into a library stay on top of it: nobody shuffles
    /// (wrong, CR 701.24a).
    ChosenCardsLibraryUnshuffled,
    /// Only the exile of a target is linked to the ability that refers to "the
    /// exiled card": one chosen as the ability resolves is not, so nothing
    /// returns (wrong, CR 607.2a).
    ChosenExileUnlinked,
    /// Of the tokens an ability creates at once only the first is linked to the one that asks for those "created
    /// with" its source (wrong, CR 607.2c).
    OnlyFirstTokenLinked,
    /// "Blocked this turn" holds only while the creature is blocking, and of one that was put onto the
    /// battlefield blocking (wrong, CR 509.1g).
    BlockedThisTurnIsBlocking,
    /// "Controlled since the turn began" holds of every permanent (wrong, CR 302.6).
    SinceTurnBeganIsAlways,
    /// The cards of a look put back on top or on the bottom skip the looker's
    /// order choice and stay in slot order (wrong, CR 401.4).
    LookOrderIgnored,
    /// "Put every card that passes into your hand" lets the player leave some:
    /// the take reads as "any number" (wrong, CR 608.2h).
    EveryCardTakeIsOptional,
    /// "You may put a card from your hand onto the battlefield" asks a yes or
    /// no (naming no card) before the pick list, instead of posing the one
    /// "up to one" pick list alone (wrong, CR 608.2d).
    MaySetAsksYesNo,
    /// A created combat-damage prevention shield drops its combat qualifier,
    /// so noncombat damage is prevented too (wrong, CR 615.1, 510.2).
    CreatedShieldDropsCombatOnly,
    /// Created shield definitions compiled on activated and triggered ability
    /// rows are dropped, so the program serves none for them (wrong, CR 615.1,
    /// 602.2, 603.3).
    AbilityCreatedShieldDropped,
    /// A compiled layer-6 keyword removal (`Change::LoseKeyword`) drops its
    /// keyword mask to 0, so the permanent keeps the keyword (wrong, CR 613.1f).
    LoseKeywordDropsBits,
    /// Umbra armor (`Repl::UmbraArmor`) is dropped at compile time, so the
    /// enchanted permanent is destroyed instead of the Aura (wrong, CR 702.89a).
    UmbraArmorDropped,
    /// A one-shot total-damage prevention shield (`ReplacementLimit::TotalDamage`)
    /// clamps its amount to 1 instead of lowering N (wrong, CR 615.7).
    PreventNextClampedToOne,
    /// A chosen-source prevention shield (`ChooseObjects(DamageSources)` +
    /// `CreateReplacement(NextOccurrence)`) drops its source filter to
    /// `Filter::Any`, offering non-matching sources (wrong, CR 615.9, 608.2d).
    PreventSourceDropsFilter,
    /// `EnteredThisTurn` candidate history filter inverts its polarity, so
    /// positive filters match permanents from prior turns and negated filters
    /// match only those that entered this turn (wrong, CR 403.4, 115.1, 603.4).
    EnteredThisTurnFilterInverted,
    /// `WasDealtDamageThisTurn` candidate history filter inverts its polarity,
    /// so positive filters match undamaged permanents and negated filters match
    /// damaged ones (wrong, CR 120.3, 115.1, 608.2h).
    WasDealtDamageThisTurnFilterInverted,
    /// `AttackedThisTurn` candidate history filter inverts its polarity, so
    /// positive filters match permanents that did not attack and negated
    /// filters match those that attacked (wrong, CR 508.6, 603.4).
    AttackedThisTurnFilterInverted,
    /// `DealtDamageThisTurn` candidate history filter inverts its polarity, so
    /// positive filters match permanents that did not deal damage and negated
    /// filters match those that dealt damage (wrong, CR 120.2a, 115.1).
    DealtDamageThisTurnFilterInverted,
    /// Filtered per-turn spell-cast history lowering (`NoncreatureSpellsCast`,
    /// `InstantSorcerySpellsCast`) drops its filter and reads `SpellsCast`
    /// instead (wrong, CR 601.2i, 205.2a).
    SpellCastHistoryDropsFilter,
    /// "Each spell you've cast this turn other than the first" counts the first too (wrong, CR 601.2i).
    CastsWithTheFirst,
    /// "If it wasn't cast or no mana was spent to cast it" holds when mana was spent (wrong, CR 601.2h).
    UnpaidEntryAsksForMana,
    /// Per-turn sacrifice history lowering reads every seat's sacrifices
    /// (`PlayerSet::All`) instead of only the named player's (wrong, CR 500.4,
    /// 701.21a).
    SacrificeHistoryEverySeat,
    /// Battlefield `Move` arrival lowering drops entering counters and lowers
    /// to a plain `Library::Put` instead of `PutOntoBattlefieldWithCounters`
    /// (wrong, CR 122.6, 614.1c).
    BattlefieldArrivalDropsCounters,
    /// Battlefield `Move` arrival lowering with counters drops the `tapped`
    /// flag so the permanent enters untapped (wrong, CR 400.6, 614.1d).
    BattlefieldArrivalIgnoresTapped,
    /// Returning exiled cards (`ObjSet::Moved` / `MovedWhere`) onto the
    /// battlefield under their owner's control lowers to the ability's
    /// controller instead of each card's owner (wrong, CR 400.7, 110.2a).
    ExileReturnUnderController,
    /// Compiling `Dest::BattlefieldUnderOwner` overwrites the tapped entry flag
    /// with `PUT_OWNER` instead of combining them, so tapped returns enter
    /// untapped (wrong, CR 406.1, 614.1d).
    PutUnderOwnerDropsTapped,
    /// `DamageGrouping::Source` lowers as `Per::SourceRecipient`, so a source
    /// dealing simultaneous damage to several recipients triggers once per
    /// recipient instead of once per source with summed amount (wrong, CR
    /// 603.2c, 120.3, 510.2).
    DamageGroupingSourcePerPair,
    /// Required additional spell cost lowering drops fixed life and move
    /// non-mana parts (wrong, CR 118.3, 118.8).
    RequiredAdditionalLifeMoveDropped,
    /// Required additional spell cost lowering drops tap-untapped non-mana
    /// parts (wrong, CR 601.2b, 601.2h).
    RequiredAdditionalTapDropped,
    /// Filtered lure (`BeBlocked` with a blocker filter and `Each`) drops its
    /// blocker filter and lowers as unrestricted `MustBeBlockedByAll`, forcing
    /// non-matching creatures to block too (wrong, CR 509.1c).
    FilteredLureDropsFilter,
    /// Host-controller attack requirement (`MustAttackHostController`) lowers
    /// as plain `MustAttack`, allowing attackers to attack other opponents
    /// instead of the enchanted permanent's controller (wrong, CR 508.1d).
    MustAttackHostControllerAsAny,
    /// Standalone `ExileTop` lowering replaces the named player with
    /// `PlayerRef::You`, exiling from the controller's library instead of the
    /// named player's (wrong, CR 401.1, 406.1).
    ExileTopAlwaysYou,
    /// Standalone `ExileTop` lowering clamps its count to `1` instead of
    /// lowering `n` (wrong, CR 406.1, 608.2c).
    ExileTopCountOne,
    /// Revealed-hand discard lowering (`hand_discard`) drops its card filter
    /// to `Filter::Any`, offering non-matching cards (e.g. lands or creatures)
    /// in the `CHOOSE_OBJS` pick list (wrong, CR 608.2d, 701.9a).
    HandDiscardDropsFilter,
    /// Filtered turn-duration die-exile lowering (`DieExileMatching`) drops
    /// its permanent filter to `Filter::Any`, exiling every dying permanent
    /// instead of only matching ones (wrong, CR 614.1a, 614.6).
    DieExileMatchingDropsFilter,
    /// Player damage-prevention lowering (`PreventToPlayers`) drops its source
    /// filter to `Filter::Any`, preventing non-matching sources too (wrong, CR
    /// 615.1, 615.1a).
    PreventToPlayersDropsSource,
    /// `ObjectsAndPlayers` damage-prevention lowering drops its permanent
    /// prevention half (`PreventToObject`), leaving permanents unprotected
    /// (wrong, CR 615.1, 615.1a, 615.3).
    PreventObjectsAndPlayersDropsObjects,
    /// An optional action on targets, or on the card a hideaway exiled, asks
    /// its yes or no even when no target was chosen or no card is left in
    /// exile, so the question has nothing to do (wrong, CR 608.2d).
    MayWithoutTargetAsks,
    /// "Its owner puts it on the top or bottom" poses the choice to the
    /// controller of the spell instead (wrong, CR 401.4).
    TopOrBottomControllerDecides,
    /// "On your choice of the top or bottom of its owner's library" poses the choice to the
    /// owner of the card instead (wrong, CR 401.4).
    YourTopOrBottomOwnerDecides,
    /// "A player discards one or more cards" triggers once for all players that do so at once (wrong, CR 603.2c).
    DiscardsOfEachPlayerAsOne,
    /// A spell's later paragraph is left out (wrong, CR 608.2c).
    LaterParagraphLost,
    /// A spell's later paragraph is followed before the first (wrong, CR 608.2c).
    LaterParagraphFirst,
    /// What a graveyard's or hand's ability has happen later is the card's own first trigger (wrong, CR 603.7a).
    ScopedLaterTriggerIsTheFirst,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::LaterParagraphLost, &["608.2h", "700.2", "702.33d", "702.148a"], &["a-real-counterspell-counts-the-soldier-that-its-kicker-made-first", "a-real-lesson-finds-a-land-or-with-its-kicker-a-shrine-too-and-gains-life", "a-real-wolf-hunt-returns-a-wolf-or-cleaved-any-creature-and-draws", "a-real-snow-charm-changes-one-permanent-and-draws-in-the-next-upkeep"]),
    (M::LaterParagraphFirst, &["608.2h"], &["a-real-counterspell-counts-the-soldier-that-its-kicker-made-first"]),
    (M::ScopedLaterTriggerIsTheFirst, &["113.6b", "702.57b"], &["a-real-officer-leaves-a-card-to-play-and-comes-back-as-a-token-for-a-turn", "a-real-knight-foretells-the-life-of-a-creatures-damage"]),
    (M::DiscardsOfEachPlayerAsOne, &["700.1"], &["a-real-creature-deals-damage-once-for-each-player-that-discards-at-the-same-time"]),(M::DiscardsOfEachPlayerAsOne, &["701.17a"], &["a-real-creature-makes-one-token-for-each-player-who-mills-creatures"]),(
    M::InsteadBranchDropped,
    &["616.1a", "614.15"],
    &["a-self-replacement-applies-before-another-replacement"],
),
(
    M::InsteadBranchDropped,
    &["614.15"],
    &["a-self-replacement-applies-before-another-replacement"],
),
(
    M::CdaSizeAsModifier,
    &["604.3a"],
    &["a-counted-size-cda-is-set-in-the-first-size-layer"],
),
(
    M::AnchorTestsOtherWord,
    &["614.12c", "603.2d"],
    &[
        "a-chosen-anchor-word-ability-works-as-the-card-enters",
        "a-real-enchantment-with-its-first-word-doubles-an-attack-trigger-and-makes-no-token",
        "a-real-enchantment-with-its-second-word-makes-a-token-and-doubles-no-attack-trigger",
    ],
),
(
    M::OthersCountTheObjectItself,
    &["608.2h"],
    &["a-real-creature-puts-a-counter-for-each-other-zombie-that-entered"],
),
(
    M::FaceDownEntryNotAsked,
    &["708.3"],
    &["a-real-creature-does-not-grow-for-a-creature-that-entered-face-up"],
),
(
    M::TopOrBottomControllerDecides,
    &["401.4"],
    &["the-owner-of-a-stolen-creature-picks-top-or-bottom"],
),
(
    M::YourTopOrBottomOwnerDecides,
    &["401.4"],
    &[
        "a-real-sorcery-puts-another-players-card-where-its-controller-chooses",
        "a-real-dragon-that-died-goes-where-the-player-who-controlled-it-chooses",
    ],
),
(
    M::LibraryFromTopIsTop,
    &["401.7"],
    &[
        "a-card-that-died-goes-third-from-the-top",
        "third-from-the-top-of-a-two-card-library-is-the-bottom",
        "a-real-spell-puts-a-permanent-beneath-x-cards-of-its-owners-library",
        "a-real-construct-puts-one-permanent-of-each-opponent-third-from-the-top",
    ],
),
(
    M::SourceBecameReadsGraveyardOnly,
    &["400.7e"],
    &["third-from-the-top-of-a-two-card-library-is-the-bottom"],
),
(
    M::ShuffledSetShufflesPerCard,
    &["701.24d"],
    &["shuffling-an-empty-set-into-a-library-still-shuffles-it"],
),
(
    M::BatchedShuffleDropped,
    &["701.24a"],
    &["batched-shuffle-puts-cards-in-library-then-shuffles"],
),
(
    M::RegenerateSelfDropped,
    &["701.19b"],
    &["a-real-static-regeneration-replaces-each-destruction"],
),
(
    M::PreventAmountDropped,
    &["615.10"],
    &["a-real-static-prevention-of-one-applies-to-each-damage-event"],
),
(
    M::PreventRiderDropped,
    &["615.5"],
    &["a-real-prevention-with-a-life-gain-rider-gains-what-it-prevented"],
),
(
    M::PreventAmountSourceDropped,
    &["615.10", "609.7"],
    &[
        "a-real-prevention-from-a-red-source-spares-other-colours",
        "a-real-prevention-from-opponents-sources-spares-your-own",
        "a-real-prevention-from-creatures-or-artifacts-reads-the-source-type",
    ],
),
(
    M::PayOtherPlayerIsYou,
    &["118.12a"],
    &[
        "a-real-counterspell-asks-the-target-spells-controller-to-pay",
        "a-real-cast-trigger-asks-the-caster-to-pay",
    ],
),
(
    M::MayMoveEffectAlways,
    &["601.2c"],
    &["a-real-may-exile-of-the-target-gains-life-only-if-done"],
),
(M::PutCardArmAlways, &["118.12"], &["a-real-creature-that-becomes-tapped-returns-no-land-when-none-was-put", "a-real-saga-draws-a-card-when-no-hero-is-put", "a-real-saga-draws-a-card-with-no-hero-to-put", "a-real-creature-stays-when-its-player-puts-no-creature", "a-real-attacker-exiles-nothing-when-no-spell-is-put-back"]),
(M::PutCardMustArrive, &["118.11"], &["a-real-creature-goes-back-though-the-creature-put-is-exiled-instead", "a-real-creature-stays-though-the-card-put-for-it-goes-to-the-command-zone", "a-real-card-is-drawn-though-the-card-put-goes-to-the-command-zone"]),
(M::PutCardArmNever, &["118.12"], &["a-real-creature-untaps-for-the-wolf-it-put", "a-real-creature-that-becomes-tapped-trades-a-land-for-one-at-the-end-step", "a-real-saga-puts-a-small-hero-and-draws-nothing", "a-real-creature-puts-a-creature-of-its-x-and-goes-back-to-the-hand", "a-real-creature-goes-back-though-the-creature-put-is-exiled-instead", "a-real-creature-turned-up-puts-a-card-with-morph-and-goes-back", "a-real-attacker-buries-a-spell-in-the-library-and-plays-two-cards"]),
(M::CommandZoneIsHand, &["903.3d"], &["a-real-spell-returns-each-commander-a-player-controls-to-the-command-zone"]),
(M::RandomBottomIsTop, &["401.4"], &["a-real-creature-puts-a-whole-graveyard-on-the-bottom-in-a-random-order"]),
(
    M::ChosenColourIsWhite,
    &["601.2c", "122.1b"],
    &[
        "a-real-spell-grants-protection-from-the-colour-chosen-as-it-resolves",
        "a-real-creature-gets-the-one-counter-chosen-of-four",
    ],
),
(
    M::GrantedProtectionColourless,
    &["601.2c"],
    &["a-real-spell-grants-protection-from-the-colour-chosen-as-it-resolves"],
),
(
    M::YardAbilityFromHand,
    &["113.6b"],
    &["a-real-graveyard-ability-works-only-from-its-owners-graveyard"],
),
(
    M::YardStaticOnBattlefield,
    &["113.6b"],
    &["a-real-graveyard-static-works-only-from-its-owners-graveyard"],
),
(
    M::YardEnterGrantDropped,
    &["614.1c", "614.12"],
    &["a-graveyard-entry-grant-adds-one-counter-to-your-human"],
),
(
    M::EnterCopyConditionDropped,
    &["702.128a", "707.9b"],
    &["a-copied-embalmed-token-is-not-itself-embalmed"],
),
(
    M::ChosenCardsFromHand,
    &["601.2c"],
    &["a-real-target-player-exiles-a-card-of-their-own-graveyard"],
),
(
    M::ChosenCardsCountOne,
    &["601.2c"],
    &["a-real-target-opponent-exiles-two-cards-of-their-hand"],
),
(
    M::CreatedTokenAttachDropped,
    &["701.3"],
    &["a-real-equipment-attaches-to-the-token-it-creates"],
),
(
    M::StrictStartLifeReadsAtLeast,
    &["611.3a"],
    &["a-real-static-needs-more-life-than-the-start"],
),
(
    M::DrawHistoryEverySeat,
    &["121.2"],
    &[
        "a-real-spell-counts-the-cards-its-controller-drew-this-turn",
        "a-real-spell-counts-the-cards-its-target-player-drew-this-turn",
        "a-real-end-step-if-reads-only-its-controllers-draws",
    ],
),
(
    M::LeftHistoryEverySeat,
    &["701.8a"],
    &["a-real-revolt-spell-ignores-an-opponents-permanent-leaving"],
),
    (
        M::DamageMultiplyRecipientsRestricted,
        &["614.1a"],
        &[
            "a-real-your-source-doubler-multiplies-damage-to-any-recipient",
            "a-real-any-source-doubler-multiplies-every-sources-damage",
        ],
    ),
    (
        M::ChosenLibraryNoOrder,
        &["401.4"],
        &[
            "put-two-cards-from-hand-on-top-of-library-in-any-order",
            "a-real-choice-of-the-bottom-lets-the-owner-order-the-two-cards",
        ],
    ),
    (
        M::ChosenCardsLibraryUnshuffled,
        &["701.24a"],
        &["a-real-card-chosen-from-the-hand-is-shuffled-into-the-library"],
    ),
    (
        M::OnlyFirstTokenLinked,
        &["607.2c"],
        &["a-real-creature-exiles-both-tokens-it-created-where-one-is-doubled"],
    ),
    (
        M::BlockedThisTurnIsBlocking,
        &["509.1g"],
        &[
            "a-real-sacrifice-asks-for-what-blocked-though-it-left-combat",
            "a-real-spell-shrinks-every-creature-that-blocked-though-one-left-combat",
        ],
    ),
    (
        M::SinceTurnBeganIsAlways,
        &["302.6"],
        &[
            "a-real-creature-is-sacrificed-unless-it-attacked-or-came-this-turn",
            "a-real-enchantment-asks-for-a-creature-controlled-since-the-turn-began",
        ],
    ),
    (
        M::ChosenExileUnlinked,
        &["607.2a"],
        &[
            "a-real-land-exiled-by-a-choice-returns-when-the-permanent-leaves",
            "two-real-permanents-each-return-the-land-chosen-for-them",
            "a-real-copy-of-each-card-exiled-with-a-permanent-is-cast-or-not",
            "a-real-creature-exiles-two-lands-at-once-and-returns-both",
            "a-real-creature-exiles-two-cards-of-one-graveyard-and-buries-both-as-it-leaves",
            "creatures-have-the-abilities-of-each-land-a-real-golem-exiled-at-once",
            "a-real-vehicle-is-as-large-as-the-number-of-cards-exiled-with-it",
            "a-real-walker-puts-a-creature-card-it-exiled-onto-the-battlefield",
        ],
    ),
    (
        M::LookOrderIgnored,
        &["401.4"],
        &["look-at-more-cards-than-the-library-holds-and-put-them-back-in-any-order"],
    ),
    (
        M::EveryCardTakeIsOptional,
        &["608.2h"],
        &["a-reveal-that-puts-every-land-in-hand-leaves-none"],
    ),
    (
        M::MaySetAsksYesNo,
        &["608.2d"],
        &[
            "a-real-may-put-from-hand-is-one-pick-list",
            "a-real-may-put-from-hand-with-no-candidate-asks-nothing",
            "a-real-may-put-a-hand-card-on-the-bottom-then-draw-is-one-pick-list",
            "a-real-may-put-a-hand-card-on-the-bottom-with-an-empty-hand-asks-nothing",
            "a-real-free-cast-from-hand-is-one-pick-list",
            "a-real-pirate-does-not-ask-about-a-discarded-card-that-cannot-be-cast",
            "a-real-revealed-card-with-no-legal-target-is-not-asked-about",
            "a-real-look-at-six-lands-asks-about-no-cast",
            "a-once-each-turn-action-with-a-payment-is-taken-when-the-payment-is-made",
        ],
    ),
    (
        M::CreatedShieldDropsCombatOnly,
        &["615.1"],
        &[
            "a-real-spell-prevents-all-combat-damage-this-turn",
            "a-real-activated-ability-prevents-all-combat-damage-this-turn",
            "a-real-triggered-ability-prevents-all-combat-damage-this-turn",
        ],
    ),
    (
        M::AbilityCreatedShieldDropped,
        &["615.1"],
        &[
            "a-real-activated-ability-prevents-all-combat-damage-this-turn",
            "a-real-triggered-ability-prevents-all-combat-damage-this-turn",
        ],
    ),
    (
        M::LoseKeywordDropsBits,
        &["613.1f"],
        &["a-real-card-removes-flying-in-layer-six"],
    ),
    (
        M::UmbraArmorDropped,
        &["702.89", "702.89a"],
        &["umbra-armor-replaces-destruction-of-enchanted-permanent"],
    ),
    (
        M::PreventNextClampedToOne,
        &["615.7"],
        &["a-real-spell-prevents-the-next-three-damage-to-any-target"],
    ),
    (
        M::PreventSourceDropsFilter,
        &["615.9"],
        &["a-real-chosen-source-shield-filters-by-colour-and-consumes-once"],
    ),
    (
        M::EnteredThisTurnFilterInverted,
        &["403.4", "603.4"],
        &[
            "a-real-spell-targets-only-a-creature-that-entered-this-turn",
            "a-real-end-step-trigger-returns-only-if-it-did-not-enter-this-turn",
        ],
    ),
    (
        M::WasDealtDamageThisTurnFilterInverted,
        &["120.3"],
        &[
            "a-real-spell-targets-only-a-creature-dealt-damage-this-turn",
            "a-real-enters-trigger-draws-only-if-destroyed-creature-was-undamaged",
        ],
    ),
    (
        M::AttackedThisTurnFilterInverted,
        &["508.6"],
        &[
            "a-real-end-step-trigger-sacrifices-only-if-it-attacked-this-turn",
            "a-real-end-step-trigger-counts-only-creatures-that-did-not-attack",
        ],
    ),
    (
        M::DealtDamageThisTurnFilterInverted,
        &["120.3"],
        &[
            "a-real-spell-targets-only-a-creature-that-dealt-damage-this-turn",
            "a-real-spell-sacrifices-only-a-creature-that-dealt-damage-this-turn",
        ],
    ),
    (
        M::SpellCastHistoryDropsFilter,
        &["601.2"],
        &["a-real-card-reads-filtered-spell-cast-tallies-this-turn"],
    ),
    (
        M::CastsWithTheFirst,
        &["122.6"],
        &["a-real-rogue-token-grows-with-each-spell-but-the-first"],
    ),
    (
        M::UnpaidEntryAsksForMana,
        &["614.1c"],
        &[
            "a-real-commando-enters-with-counters-only-when-nobody-paid-for-it",
            "a-real-commando-that-was-plotted-enters-with-counters",
        ],
    ),
    (
        M::SacrificeHistoryEverySeat,
        &["500.4"],
        &["a-real-card-reads-this-turns-sacrifice-count-and-resets"],
    ),
    (
        M::BattlefieldArrivalDropsCounters,
        &["122.6"],
        &[
            "a-real-return-enters-with-counters-and-keyword-counters",
            "a-blinked-card-returns-under-its-owner-with-the-counter",
            "a-real-activated-blink-returns-its-target-with-the-counter",
        ],
    ),
    (
        M::BattlefieldArrivalIgnoresTapped,
        &["400.7e"],
        &["a-real-arrival-enters-tapped-with-counters-or-under-target-player"],
    ),
    (
        M::ExileReturnUnderController,
        &["400.7"],
        &["a-real-exile-and-return-returns-each-card-under-its-owners-control"],
    ),
    (
        M::PutUnderOwnerDropsTapped,
        &["406.1"],
        &["a-real-exile-and-return-returns-tapped-and-drops-tokens"],
    ),
    (
        M::DamageGroupingSourcePerPair,
        &["120.3", "603.2c"],
        &[
            "a-real-per-source-combat-damage-trigger-fires-once-per-source",
            "a-real-per-source-damage-aura-sums-trample-damage",
        ],
    ),
    (
        M::RequiredAdditionalLifeMoveDropped,
        &["118.3"],
        &["a-real-spell-pays-required-life-and-move-additional-costs"],
    ),
    (
        M::RequiredAdditionalTapDropped,
        &["601.2g"],
        &["a-real-spell-pays-required-tap-additional-cost"],
    ),
    (
        M::FilteredLureDropsFilter,
        &["509.1c"],
        &["a-real-creature-lures-all-flyers-to-block-it"],
    ),
    (
        M::MustAttackHostControllerAsAny,
        &["508.1d"],
        &["a-real-aura-forces-all-creatures-to-attack-hosts-controller"],
    ),
    (
        M::ExileTopAlwaysYou,
        &["401.1"],
        &["a-real-exile-top-removes-cards-from-the-named-players-library"],
    ),
    (
        M::ExileTopCountOne,
        &["406.1"],
        &["a-real-exile-top-moves-top-cards-face-up-before-search"],
    ),
    (
        M::HandDiscardDropsFilter,
        &["700.2"],
        &["a-real-revealed-hand-discard-offers-one-filtered-pick-list"],
    ),
    (
        M::DieExileMatchingDropsFilter,
        &["614.6"],
        &["a-real-spell-exiles-dying-opponents-creatures-this-turn"],
    ),
    (
        M::PreventToPlayersDropsSource,
        &["615.1"],
        &["a-real-spell-prevents-creature-damage-to-players-this-turn"],
    ),
    (
        M::PreventObjectsAndPlayersDropsObjects,
        &["615.1", "615.3"],
        &["a-real-spell-prevents-damage-to-you-and-your-permanents"],
    ),
    (
        M::MayWithoutTargetAsks,
        &["608.2d"],
        &[
            "a-may-return-with-no-target-is-not-asked",
            "a-may-play-with-no-exiled-card-is-not-asked",
            "a-real-gift-that-left-the-battlefield-makes-no-ally",
            "a-real-gift-of-a-permanent-that-changed-sides-is-not-offered",
            "a-real-equipment-is-not-offered-to-a-creature-that-changed-sides",
            "a-real-swap-does-nothing-once-its-creature-is-the-weaker",
            "a-real-may-pump-of-an-illegal-target-is-not-asked",
            "a-real-two-may-pumps-skip-their-shared-illegal-target",
            "a-real-token-copy-may-attach-skips-illegal-target",
            "a-real-may-if-you-do-first-target-illegal-is-not-asked",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LaterParagraphLost, "gx-front::lower::dedup"),
    (M::LaterParagraphFirst, "gx-front::lower::dedup"),
    (M::ScopedLaterTriggerIsTheFirst, "gx-compile::cycling"),
    (M::DiscardsOfEachPlayerAsOne, "gx-compile::discard"),(M::InsteadBranchDropped, "gx-front::lower::flow"),
    (M::CdaSizeAsModifier, "gx-compile::cda"),
    (M::AnchorTestsOtherWord, "gx-compile::anchor"),
    (M::OthersCountTheObjectItself, "gx-front::lower::history"),
    (M::FaceDownEntryNotAsked, "gx-front::lower::history"),
    (M::LibraryFromTopIsTop, "gx-compile::routine::dest"),
    (M::TopOrBottomControllerDecides, "gx-compile::routine::dest"),
    (M::YourTopOrBottomOwnerDecides, "gx-compile::routine::dest"),
    (M::SourceBecameReadsGraveyardOnly, "gx-compile::routine::follow"),
    (M::ShuffledSetShufflesPerCard, "gx-compile::routine::dest"),
    (M::BatchedShuffleDropped, "gx-compile::routine::dest"),
    (M::RegenerateSelfDropped, "gx-compile::routine::m1p_zonerepl"),
    (M::PreventAmountDropped, "gx-compile::routine::m1p_dmgrepl"),
    (M::PreventAmountSourceDropped, "gx-compile::routine::m1p_dmgrepl"),
    (M::PreventRiderDropped, "gx-compile::replace"),
    (M::PayOtherPlayerIsYou, "gx-front::lower::pay"),
    (M::MayMoveEffectAlways, "gx-front::lower::pay::moved"),
    (M::PutCardArmAlways, "gx-compile::routine::flow::may::pick"),
    (M::PutCardMustArrive, "gx-compile::routine::flow"),
    (M::PutCardArmNever, "gx-compile::routine::flow::may::pick"),
    (M::CommandZoneIsHand, "gx-compile::routine::dest"),
    (M::RandomBottomIsTop, "gx-compile::routine::dest"),
    (M::ChosenColourIsWhite, "gx-compile::routine::choose_among"),
    (M::GrantedProtectionColourless, "gx-compile::layout::keyword"),
    (M::YardAbilityFromHand, "gx-compile::cycling"),
    (M::YardStaticOnBattlefield, "gx-compile::cycling"),
    (M::YardEnterGrantDropped, "gx-compile::cycling"),
    (M::EnterCopyConditionDropped, "gx-compile::enter"),
    (M::ChosenCardsFromHand, "gx-compile::routine::put_from_hand"),
    (M::ChosenCardsCountOne, "gx-compile::routine::put_from_hand"),
    (M::CreatedTokenAttachDropped, "gx-front::lower::attach"),
    (M::StrictStartLifeReadsAtLeast, "gx-front::lower::statics"),
    (M::DrawHistoryEverySeat, "gx-front::lower::history"),
    (M::LeftHistoryEverySeat, "gx-front::lower::history"),
    (
        M::DamageMultiplyRecipientsRestricted,
        "gx-compile::routine::m1p_dmgrepl",
    ),
    (
        M::ChosenLibraryNoOrder,
        "gx-compile::routine::put_from_hand",
    ),
    (
        M::ChosenCardsLibraryUnshuffled,
        "gx-compile::routine::put_from_hand",
    ),
    (M::ChosenExileUnlinked, "gx-compile::routine::linked"),
    (M::OnlyFirstTokenLinked, "gx-compile::routine::linked"),
    (M::BlockedThisTurnIsBlocking, "gx-compile::filter"),
    (M::SinceTurnBeganIsAlways, "gx-compile::filter"),
    (M::LookOrderIgnored, "gx-compile::routine::m1p_look"),
    (M::EveryCardTakeIsOptional, "gx-front::lower::library::look_read"),
    (M::MaySetAsksYesNo, "gx-compile::routine::flow"),
    (
        M::CreatedShieldDropsCombatOnly,
        "gx-front::lower::replace_made",
    ),
    (M::AbilityCreatedShieldDropped, "gx-compile::replace"),
    (M::LoseKeywordDropsBits, "gx-compile::statics"),
    (M::UmbraArmorDropped, "gx-compile::replace"),
    (
        M::PreventNextClampedToOne,
        "gx-front::lower::replace_made",
    ),
    (
        M::PreventSourceDropsFilter,
        "gx-front::lower::replace_made",
    ),
    (
        M::EnteredThisTurnFilterInverted,
        "gx-front::lower::history::object",
    ),
    (
        M::WasDealtDamageThisTurnFilterInverted,
        "gx-front::lower::history::object",
    ),
    (
        M::AttackedThisTurnFilterInverted,
        "gx-front::lower::history::object",
    ),
    (
        M::DealtDamageThisTurnFilterInverted,
        "gx-front::lower::history::object",
    ),
    (
        M::SpellCastHistoryDropsFilter,
        "gx-front::lower::history",
    ),
    (M::CastsWithTheFirst, "gx-front::lower::history"),
    (M::UnpaidEntryAsksForMana, "gx-front::lower::enter"),
    (
        M::SacrificeHistoryEverySeat,
        "gx-front::lower::history",
    ),
    (
        M::BattlefieldArrivalDropsCounters,
        "gx-front::lower::library",
    ),
    (
        M::BattlefieldArrivalIgnoresTapped,
        "gx-front::lower::library",
    ),
    (
        M::ExileReturnUnderController,
        "gx-front::lower::library",
    ),
    (
        M::PutUnderOwnerDropsTapped,
        "gx-compile::routine::library",
    ),
    (
        M::DamageGroupingSourcePerPair,
        "gx-front::lower::dmgtrig",
    ),
    (
        M::RequiredAdditionalLifeMoveDropped,
        "gx-front::lower::casting",
    ),
    (
        M::RequiredAdditionalTapDropped,
        "gx-front::lower::casting",
    ),
    (M::FilteredLureDropsFilter, "gx-front::lower::rule"),
    (M::MustAttackHostControllerAsAny, "gx-front::lower::rule"),
    (M::ExileTopAlwaysYou, "gx-front::lower::library"),
    (M::ExileTopCountOne, "gx-front::lower::library"),
    (
        M::HandDiscardDropsFilter,
        "gx-front::lower::lanes::hand_discard",
    ),
    (
        M::DieExileMatchingDropsFilter,
        "gx-front::lower::replace_made",
    ),
    (
        M::PreventToPlayersDropsSource,
        "gx-front::lower::replace_made",
    ),
    (
        M::PreventObjectsAndPlayersDropsObjects,
        "gx-front::lower::replace_made",
    ),
    (M::MayWithoutTargetAsks, "gx-compile::routine::flow"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::LaterParagraphLost => "later-paragraph-lost",
        M::LaterParagraphFirst => "later-paragraph-first",
        M::ScopedLaterTriggerIsTheFirst => "scoped-later-trigger-is-the-first",
        M::DiscardsOfEachPlayerAsOne => "discards-of-each-player-as-one",
        M::InsteadBranchDropped => "instead-branch-dropped",
        M::CdaSizeAsModifier => "cda-size-as-modifier",
        M::AnchorTestsOtherWord => "anchor-tests-other-word",
        M::OthersCountTheObjectItself => "others-count-the-object-itself",
        M::FaceDownEntryNotAsked => "face-down-entry-not-asked",
        M::LibraryFromTopIsTop => "library-from-top-is-top",
        M::TopOrBottomControllerDecides => "top-or-bottom-controller-decides",
        M::YourTopOrBottomOwnerDecides => "top-or-bottom-owner-decides",
        M::SourceBecameReadsGraveyardOnly => "source-became-reads-graveyard-only",
        M::ShuffledSetShufflesPerCard => "shuffled-set-shuffles-per-card",
        M::BatchedShuffleDropped => "batched-shuffle-dropped",
        M::RegenerateSelfDropped => "regenerate-self-dropped",
        M::PreventAmountDropped => "prevent-amount-dropped",
        M::PreventAmountSourceDropped => "prevent-amount-source-dropped",
        M::PreventRiderDropped => "prevent-rider-dropped",
        M::PayOtherPlayerIsYou => "pay-other-player-is-you",
        M::MayMoveEffectAlways => "may-move-effect-always",
        M::PutCardArmAlways => "put-card-arm-always",
        M::PutCardMustArrive => "put-card-must-arrive",
        M::PutCardArmNever => "put-card-arm-never",
        M::CommandZoneIsHand => "command-zone-is-hand",
        M::RandomBottomIsTop => "random-bottom-is-top",
        M::ChosenColourIsWhite => "chosen-colour-is-white",
        M::GrantedProtectionColourless => "granted-protection-colourless",
        M::YardAbilityFromHand => "yard-ability-from-hand",
        M::YardStaticOnBattlefield => "yard-static-on-battlefield",
        M::YardEnterGrantDropped => "yard-enter-grant-dropped",
        M::EnterCopyConditionDropped => "enter-copy-condition-dropped",
        M::ChosenCardsFromHand => "chosen-cards-from-hand",
        M::ChosenCardsCountOne => "chosen-cards-count-one",
        M::CreatedTokenAttachDropped => "created-token-attach-dropped",
        M::StrictStartLifeReadsAtLeast => "strict-start-life-reads-at-least",
        M::DrawHistoryEverySeat => "draw-history-every-seat",
        M::LeftHistoryEverySeat => "left-history-every-seat",
        M::DamageMultiplyRecipientsRestricted => "damage-multiply-recipients-restricted",
        M::ChosenLibraryNoOrder => "chosen-library-no-order",
        M::ChosenCardsLibraryUnshuffled => "chosen-cards-library-unshuffled",
        M::ChosenExileUnlinked => "chosen-exile-unlinked",
        M::OnlyFirstTokenLinked => "created-with-links-the-first",
        M::BlockedThisTurnIsBlocking => "blocked-this-turn-is-blocking",
        M::SinceTurnBeganIsAlways => "since-turn-began-is-always",
        M::LookOrderIgnored => "look-order-ignored",
        M::EveryCardTakeIsOptional => "every-card-take-is-optional",
        M::MaySetAsksYesNo => "may-set-yes-no",
        M::CreatedShieldDropsCombatOnly => "created-shield-drops-combat-only",
        M::AbilityCreatedShieldDropped => "ability-created-shield-dropped",
        M::LoseKeywordDropsBits => "lose-keyword-drops-bits",
        M::UmbraArmorDropped => "umbra-armor-dropped",
        M::PreventNextClampedToOne => "prevent-next-clamped-to-one",
        M::PreventSourceDropsFilter => "prevent-source-drops-filter",
        M::EnteredThisTurnFilterInverted => "entered-this-turn-filter-inverted",
        M::WasDealtDamageThisTurnFilterInverted => "was-dealt-damage-this-turn-filter-inverted",
        M::AttackedThisTurnFilterInverted => "attacked-this-turn-filter-inverted",
        M::DealtDamageThisTurnFilterInverted => "dealt-damage-this-turn-filter-inverted",
        M::SpellCastHistoryDropsFilter => "spell-cast-history-drops-filter",
        M::CastsWithTheFirst => "casts-with-the-first",
        M::UnpaidEntryAsksForMana => "unpaid-entry-asks-for-mana",
        M::SacrificeHistoryEverySeat => "sacrifice-history-every-seat",
        M::BattlefieldArrivalDropsCounters => "bf-arrival-drops-counters",
        M::BattlefieldArrivalIgnoresTapped => "bf-arrival-ignores-tapped",
        M::ExileReturnUnderController => "exile-return-under-controller",
        M::PutUnderOwnerDropsTapped => "put-under-owner-drops-tapped",
        M::DamageGroupingSourcePerPair => "dmgtrig-source-as-source-recipient",
        M::RequiredAdditionalLifeMoveDropped => "required-additional-life-move-dropped",
        M::RequiredAdditionalTapDropped => "required-additional-tap-dropped",
        M::FilteredLureDropsFilter => "filtered-lure-drops-filter",
        M::MustAttackHostControllerAsAny => "must-attack-host-as-any",
        M::ExileTopAlwaysYou => "exile-top-always-you",
        M::ExileTopCountOne => "exile-top-count-one",
        M::HandDiscardDropsFilter => "hand-discard-drops-filter",
        M::DieExileMatchingDropsFilter => "die-exile-matching-drops-filter",
        M::PreventToPlayersDropsSource => "prevent-to-players-drops-source",
        M::PreventObjectsAndPlayersDropsObjects => "prevent-objects-and-players-drops-objects",
        M::MayWithoutTargetAsks => "may-without-target-asks",
    }
}
