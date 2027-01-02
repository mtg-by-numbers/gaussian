// group: EngNumber + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_number`: engine points for the numbers a card reads: turns
//! begun (CR 500.1), cards kept on top (CR 701.25a), names of unlocked doors (CR 709.5), players who
//! lost (CR 104.3), a greatest power (CR 208.1), a difference, a power of a number and the counters
//! put this way (CR 107.1b, 608.2c). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")` or a wrong lowering ([`toggle`]), compiled in a debug build only.

group! {
    EngNumber;
    /// Another player's turn is one of a player's first turns (wrong, CR 102.1).
    FirstTurnsOnAnyTurn,
    /// The last of the first turns is left out (wrong, CR 500.1).
    FirstTurnsEndEarly,
    /// The cards a surveil put into the graveyard are read for those it kept (wrong, CR 701.25a).
    KeptIsTheGone,
    /// A Room with both doors unlocked has one name (wrong, CR 709.5).
    OneNameForARoom,
    /// The players still in the game are counted for those who lost (wrong, CR 104.3).
    LostAreTheLiving,
    /// The greatest mana value is read for the greatest power (wrong, CR 208.1).
    GreatestPowerIsManaValue,
    /// The difference of two numbers is the first less the second (wrong, CR 107.1b).
    DifferenceOneWay,
    /// A number to the power of zero is that number (wrong, CR 107.3a).
    PowerStartsAtTheBase,
    /// The counters that were there are counted among those put this way (wrong, CR 608.2c).
    PlacedCountsAll,
    /// Each player's number is of every player's revealed cards (wrong, CR 108.3).
    MovedSumOfEveryOwner,
    /// What is done for each object in turn order leaves out the ability's controller (wrong, CR 101.4).
    InTurnLeavesYouOut,
    /// What is done for each object put into a zone is done for one put elsewhere (wrong, CR 614.6).
    EachObjectAnywhere,
    /// The X of a cycling ability reads as 0 in the trigger of the card cycled (wrong, CR 107.3a).
    CycledXReadsZero,
    /// The X paid in a morph cost reads as 0 in the turned-face-up trigger (wrong, CR 107.3, 702.37e).
    MorphXReadsZero,
    /// An effect on the object a delayed trigger holds is on nothing (wrong, CR 603.7c).
    HeldEffectOnNothing,
    /// A delayed trigger holds none of the group an earlier instruction acted on (wrong, CR 603.7c).
    HeldGroupEmpty,
    /// Each of several attachments has to be attached (wrong, CR 608.2d).
    AttachEachForced,
    /// "Create a token and attach that Equipment to it" asks which token also when there is one
    /// (wrong, CR 608.2c, 701.3a).
    CreatedHostAskedOfOne,
    /// The total of the cards revealed is the greatest one alone (wrong, CR 608.2h).
    RevealedTotalIsTheGreatest,
    /// Each token created passes the test asked of it (wrong, CR 608.2h).
    CreatedTestIgnored,
    /// A delayed trigger does not hold what its source was attached to (wrong, CR 603.7c).
    HeldHostEmpty,
    /// The object an event is about is sacrificed whoever controls it by then (wrong, CR 701.21a).
    EventObjectSacrificedByAnyone,
    /// The count of an ability's activations leaves out the one that resolves (wrong, CR 608.2h).
    ActivationsLessThisOne,
    /// An ability whose activations are counted can be activated three times (wrong, CR 118.3).
    CountedActivationsLimited,
    /// Two equal abilities that an object was given have one count of activations (wrong, CR 113.2c).
    GivenAbilitiesShareACount,
    /// An ability an effect gave is not found among more than sixteen given ones (wrong, CR 602.5c).
    GivenAbilityLostAmongMany,
    /// An Aura goes to a player it can't enchant (wrong, CR 303.4j).
    AuraGoesToAnyPlayer,
    /// Every turn that begins is counted as an extra one (wrong, CR 500.7).
    EveryTurnIsAnExtraTurn,
    /// Any activated ability is counted as a loyalty ability (wrong, CR 606.2).
    AnyAbilityIsALoyaltyAbility,
    /// A creature that has left is not counted among those that crewed (wrong, CR 608.2h).
    CrewedByThoseStillThere,
    /// One creature crewed, however many did (wrong, CR 702.122b).
    CrewedByIsOne,
    /// A permanent that has left devoured no creature (wrong, CR 608.2h).
    DevouredOfAGoneOneIsNone,
    /// One creature was devoured, however many were (wrong, CR 702.82b).
    DevouredIsOne,
    /// The largest group with a type in common is the number of types (wrong, CR 205.2a).
    SharedTypeCountsTheTypes,
    /// "This game" is the turns before this one (wrong, CR 500.7).
    ThisGameLeavesThisTurnOut,
    /// "This game" is this turn and the last one (wrong, CR 500.7).
    ThisGameForgetsOlderTurns,
    /// One object of a group that passes is enough, whatever number is asked (wrong, CR 608.2h).
    GroupIfAsksForOne,
    /// Only the first object of a group that entered together is asked (wrong, CR 608.2h).
    GroupIfAsksTheFirst,
    /// No mana was spent on what entered (wrong, CR 603.4).
    GroupManaUnread,
    /// What entered was cast from nowhere (wrong, CR 608.2h).
    GroupCastFromUnread,
    /// Every permanent that was attached to the creature that died counts (wrong, CR 109.4).
    AttachedCountAsksNothing,
    /// One permanent was attached, however many were (wrong, CR 603.10a).
    AttachedCountIsOne,
    /// The cards a surveil put away are not known later (wrong, CR 608.2h).
    SurveilForgetsTheGone,
    /// A Room with both doors unlocked has one (wrong, CR 709.5).
    DoorsCountRooms,
    /// What a card would be as a spell is read off the card, not after the effects (wrong, CR 601.2f).
    WouldBeSpellReadsPrinted,
}

/// The `crate::toggle::on` name of a variant that breaks the front end or the compiler.
pub const fn toggle(m: M) -> Option<&'static str> {
    Some(match m {
        M::GreatestPowerIsManaValue => "static-greatest-power-is-mana-value",
        M::DifferenceOneWay => "difference-one-way",
        M::PowerStartsAtTheBase => "power-starts-at-the-base",
        M::PlacedCountsAll => "placed-counts-what-was-there",
        M::MovedSumOfEveryOwner => "moved-sum-of-every-owner",
        M::InTurnLeavesYouOut => "in-turn-leaves-you-out",
        M::EachObjectAnywhere => "each-object-anywhere",
        M::HeldEffectOnNothing => "held-effect-on-nothing",
        M::HeldGroupEmpty => "held-group-empty",
        M::AttachEachForced => "attach-each-forced",
        M::CreatedHostAskedOfOne => "created-host-asked-of-one",
        M::RevealedTotalIsTheGreatest => "revealed-total-is-the-greatest",
        M::CreatedTestIgnored => "created-test-ignored",
        M::HeldHostEmpty => "held-host-empty",
        M::EventObjectSacrificedByAnyone => "event-object-sacrificed-by-anyone",
        M::CrewedByIsOne => "crewed-by-is-one",
        M::DevouredIsOne => "devoured-is-one",
        M::SharedTypeCountsTheTypes => "shared-type-counts-the-types",
        M::ThisGameLeavesThisTurnOut => "this-game-leaves-this-turn-out",
        M::GroupIfAsksForOne => "event-group-if-asks-for-one",
        _ => return None,
    })
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FirstTurnsOnAnyTurn, "first-turns-on-any-turn"),
    (M::FirstTurnsEndEarly, "first-turns-end-early"),
    (M::KeptIsTheGone, "surveil-kept-counts-the-gone"),
    (M::OneNameForARoom, "door-names-one-for-each-room"),
    (M::LostAreTheLiving, "lost-players-are-the-living"),
    (M::CycledXReadsZero, "cycled-x-reads-zero"),
    (M::MorphXReadsZero, "morph-x-reads-zero"),
    (M::ActivationsLessThisOne, "activations-less-this-one"),
    (M::CountedActivationsLimited, "counted-activations-limited"),
    (M::GivenAbilitiesShareACount, "given-abilities-share-a-count"),
    (M::GivenAbilityLostAmongMany, "given-ability-lost-among-many"),
    (M::AuraGoesToAnyPlayer, "aura-goes-to-any-player"),
    (M::EveryTurnIsAnExtraTurn, "every-turn-is-an-extra-turn"),
    (M::AnyAbilityIsALoyaltyAbility, "any-ability-is-a-loyalty-ability"),
    (M::CrewedByThoseStillThere, "crewed-by-those-still-there"),
    (M::DevouredOfAGoneOneIsNone, "devoured-of-a-gone-one-is-none"),
    (M::ThisGameForgetsOlderTurns, "this-game-forgets-older-turns"),
    (M::GroupIfAsksTheFirst, "group-if-asks-the-first"),
    (M::GroupManaUnread, "group-mana-unread"),
    (M::GroupCastFromUnread, "group-cast-from-unread"),
    (M::AttachedCountAsksNothing, "attached-count-asks-nothing"),
    (M::AttachedCountIsOne, "attached-count-is-one"),
    (M::SurveilForgetsTheGone, "surveil-forgets-the-gone"),
    (M::DoorsCountRooms, "doors-count-rooms"),
    (M::WouldBeSpellReadsPrinted, "would-be-spell-reads-printed"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Engine points scoped to scenario claims: (mutant, rules, scenario names).
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FirstTurnsOnAnyTurn,
        &["614.12"],
        &["a-real-land-put-out-on-another-players-turn-enters-tapped"],
    ),
    (
        M::FirstTurnsEndEarly,
        &["614.12"],
        &[
            "a-real-land-enters-untapped-on-the-third-turn-and-tapped-on-the-fourth",
            "an-extra-turn-is-one-of-the-first-turns-of-a-real-land",
"a-skipped-turn-is-none-of-the-first-turns-of-a-real-land",
        ],
    ),
    (
        M::KeptIsTheGone,
        &["608.2h"],
        &[
            "a-real-surveil-that-keeps-both-draws-two",
            "a-real-surveil-that-keeps-none-draws-none",
            "a-real-surveil-of-a-library-of-one-keeps-at-most-one",
        ],
    ),
    (
        M::OneNameForARoom,
        &["709.5"],
        &["eight-names-of-unlocked-doors-win-with-a-real-room"],
    ),
    (
        M::LostAreTheLiving,
        &["104.3"],
        &["a-real-creature-grows-for-each-player-who-has-lost"],
    ),
    (
        M::GreatestPowerIsManaValue,
        &["208.1"],
        &[
            "a-real-creature-gets-the-greatest-power-in-its-controllers-graveyard",
            "a-real-creature-gets-nothing-from-a-power-below-zero",
        ],
    ),
    (
        M::DifferenceOneWay,
        &["608.2h"],
        &[
            "a-real-attacker-gets-the-difference-of-its-power-and-toughness",
            "a-real-blocker-gets-the-difference-as-the-trigger-resolves",
"a-real-token-takes-the-difference-of-two-life-totals",
"a-real-enchantment-takes-the-difference-either-way",
        ],
    ),
    (
        M::PowerStartsAtTheBase,
        &["107.3"],
        &[
            "a-real-spell-with-an-x-of-zero-draws-two-to-that-power",
            "a-real-spell-with-an-x-of-one-draws-two-to-that-power",
            "a-real-spell-with-an-x-of-four-draws-two-to-that-power",
        ],
    ),
    (
        M::PlacedCountsAll,
        &["608.2h"],
        &["a-real-ability-does-not-count-the-counters-that-were-there"],
    ),
    (
        M::MovedSumOfEveryOwner,
        &["608.2h"],
        &[
            "a-real-creature-has-each-player-lose-life-equal-to-the-value-of-the-card-they-revealed",
            "a-real-end-step-trigger-has-two-target-players-lose-life-for-each-others-top-card",
            "a-real-end-step-trigger-with-one-empty-library-loses-zero-for-the-other",
        ],
    ),
    (
        M::InTurnLeavesYouOut,
        &["608.2h"],
        &["a-real-instant-has-the-controller-of-each-permanent-it-exiled-cloak-a-card"],
    ),
    (
        M::EachObjectAnywhere,
        &["614.6"],
        &["a-real-elephant-gives-no-token-for-a-permanent-exiled-in-place-of-a-graveyard"],
    ),
    (
        M::MorphXReadsZero,
        &["702.37e"],
        &[
            "a-real-morph-x-trigger-reads-the-x-paid",
            "a-real-morph-xx-trigger-creates-x-tokens",
        ],
    ),
    (
        M::CycledXReadsZero,
        &["702.29c"],
        &[
            "a-real-card-cycled-for-three-makes-a-token-of-that-size",
            "a-real-cycle-trigger-keeps-its-x-when-the-cycling-ability-is-countered",
            "a-real-copied-cycle-trigger-keeps-its-x",
            "two-real-cards-cycled-in-turn-each-keep-their-own-x",
            "a-real-cycled-card-that-is-exiled-instead-still-reads-its-x",
            "a-real-cycled-card-keeps-its-x-while-a-replacement-is-chosen",
            "a-real-creature-card-cycled-for-two-destroys-up-to-two-artifacts",
            "a-real-creature-card-cycled-for-one-targets-only-that-mana-value",
        ],
    ),
    (
        M::HeldEffectOnNothing,
        &["603.7c"],
        &[
            "a-real-saga-takes-the-creature-it-hurt-at-the-next-combat",
            "a-real-creature-takes-its-blockers-at-the-end-of-combat-and-keeps-them",
        ],
    ),
    (
        M::HeldGroupEmpty,
        &["603.7c"],
        &[
            "a-real-spell-sacrifices-the-attackers-it-pumped-at-the-next-end-step",
            "a-real-creature-animates-two-artifacts-and-sacrifices-them-at-the-end-step",
        ],
    ),
    (
        M::AttachEachForced,
        &["608.2d"],
        &[
            "a-real-spell-attaches-each-attachment-to-a-creature-of-its-own",
            "a-real-spell-leaves-an-attachment-its-controller-declines",
            "a-real-aura-that-enters-may-be-moved-to-the-token-made-for-it",
        ],
    ),
    (
        M::CreatedHostAskedOfOne,
        &["701.3"],
        &[
            "a-real-stolen-equipment-is-attached-to-the-token-made-with-it",
            "a-real-equipment-cast-for-two-is-attached-to-the-token-its-counters-keep-alive",
        ],
    ),
    (
        M::RevealedTotalIsTheGreatest,
        &["608.2h"],
        &[
            "a-real-creature-enters-with-the-total-mana-value-of-the-revealed-cards",
            "a-real-creature-counts-only-the-cards-players-could-reveal",
        ],
    ),
    (
        M::CreatedTestIgnored,
        &["608.2h"],
        &[
            "a-real-token-copy-that-is-a-creature-stays-as-it-is",
            "a-real-copy-of-an-enchantment-untaps-and-scries-only-for-an-aura",
        ],
    ),
    (
        M::CreatedTestIgnored,
        &["608.2h"],
        &[
            "a-real-token-copy-of-an-aura-enters-attached",
            "a-real-token-copy-of-an-enchantment-creature-keeps-printed-values",
            "a-real-token-copy-of-a-double-faced-enchantment-is-double-faced",
            "a-real-token-copy-of-a-double-faced-back-face-stays-on-that-face",
        ],
    ),
    (
        M::HeldHostEmpty,
        &["603.7c"],
        &["a-real-equipment-sacrificed-as-a-cost-takes-its-bearer-at-the-end-step"],
    ),
    (
        M::EventObjectSacrificedByAnyone,
        &["701.21a"],
        &["a-real-aura-takes-no-creature-that-another-player-took"],
    ),
    (
        M::ActivationsLessThisOne,
        &["608.2h"],
        &[
            "a-real-creature-activated-four-times-is-sacrificed-at-the-end-step",
            "a-real-ability-counts-its-activations-under-each-controller",
        ],
    ),
    (
        M::CountedActivationsLimited,
        &["118.3"],
        &["a-real-ability-that-counts-its-activations-has-no-limit"],
    ),
    (
        M::GivenAbilitiesShareACount,
        &["113.2c"],
        &["two-real-given-abilities-that-count-their-activations-count-apart"],
    ),
    (
        M::GivenAbilityLostAmongMany,
        &["602.5c"],
        &["a-real-once-each-turn-ability-stays-used-among-more-than-sixteen-others"],
    ),
    (M::AuraGoesToAnyPlayer, &["303.4j"], &["a-real-aura-stays-where-it-is-when-the-attacker-is-protected-from-it", "a-real-aura-that-changed-controller-is-not-attached-to-its-new-controller"]),
    (M::EveryTurnIsAnExtraTurn, &["608.2h"], &["a-real-spacecraft-counts-no-extra-turn-of-another-player"]),
    (M::AnyAbilityIsALoyaltyAbility, &["603.4"], &["a-real-attack-hears-of-no-ability-that-is-not-a-loyalty-ability"]),
    (M::CrewedByThoseStillThere, &["702.122b"], &["a-real-vehicle-counts-a-creature-of-its-crew-that-has-died"]),
    (M::CrewedByIsOne, &["702.122b"], &["a-real-vehicle-makes-a-treasure-for-each-creature-that-crewed-it"]),
    (M::DevouredOfAGoneOneIsNone, &["702.82b"], &["a-real-creature-that-died-still-draws-for-what-it-devoured"]),
    (
        M::DevouredIsOne,
        &["702.82b"],
        &[
            "a-real-creature-that-died-still-draws-for-what-it-devoured",
            "a-real-creature-makes-a-player-discard-for-each-it-devoured",
            "a-real-creature-gains-two-life-for-each-it-devoured",
        ],
    ),
    (M::SharedTypeCountsTheTypes, &["205.2a"], &["a-real-saga-gives-life-when-every-card-exiled-with-it-is-a-creature"]),
    (
        M::ThisGameLeavesThisTurnOut,
        &["608.2h"],
        &[
            "a-real-spacecraft-takes-one-extra-turn-a-game",
            "a-real-spell-is-free-while-its-player-has-cast-none-this-game",
        ],
    ),
    (M::ThisGameForgetsOlderTurns, &["608.2h"], &["a-real-spacecraft-remembers-an-extra-turn-of-many-turns-ago"]),
    (M::GroupIfAsksForOne, &["608.2h"], &["a-real-trigger-draws-for-creatures-that-were-not-cast"]),
    (M::GroupIfAsksTheFirst, &["608.2h"], &["a-real-trigger-counts-one-of-the-group-from-a-graveyard"]),
    (M::GroupManaUnread, &["603.4"], &["a-real-trigger-draws-nothing-for-a-creature-cast-for-mana", "a-real-trigger-draws-nothing-for-itself-cast-for-mana"]),
    (
        M::GroupCastFromUnread,
        &["608.2h"],
        &[
            "a-real-trigger-hears-a-creature-cast-from-a-graveyard",
            "a-real-trigger-remembers-a-creature-that-left-before-it-resolves",
            "a-real-graveyard-cast-trigger-copies-the-first-spell",
            "a-real-enchantment-exiles-creatures-and-lets-owners-play-them-while-exiled",
        ],
    ),
    (M::AttachedCountAsksNothing, &["608.2h"], &["a-real-trigger-draws-nothing-for-another-players-aura", "a-real-trigger-draws-for-each-of-your-auras-on-the-creature-that-died"]),
    (M::AttachedCountIsOne, &["608.2h"], &["a-real-trigger-draws-for-each-of-your-auras-on-the-creature-that-died"]),
    (M::SurveilForgetsTheGone, &["608.2h"], &["a-real-surveil-gives-back-the-card-it-put-away", "a-real-surveil-gives-back-a-card-worth-the-life-gained"]),
    (M::DoorsCountRooms, &["709.5"], &["a-real-room-counts-each-unlocked-door-as-its-token-is-made", "a-real-static-counts-both-doors-of-one-room"]),
    (
        M::WouldBeSpellReadsPrinted,
        &[
            "601.2f", "601.3e", "708.4", "106.6", "702.37c", "205.1", "109.3",
        ],
        &[
            "a-real-spell-to-be-is-an-enchantment-for-what-it-costs",
            "a-real-spell-to-be-that-is-taxed-is-not-offered-for-its-printed-cost",
            "a-real-face-down-spell-to-be-is-an-enchantment-too",
            "a-real-prototyped-spell-to-be-is-an-enchantment-too",
            "a-real-back-face-to-be-is-an-enchantment-too",
            "a-real-spell-to-be-has-flash-as-the-enchantment-it-will-be",
            "a-real-graveyard-spell-to-be-has-the-type-an-effect-adds",
            "a-real-face-down-graveyard-spell-to-be-has-the-type-an-effect-adds",
            "a-real-next-spell-permission-takes-a-spell-to-be-of-every-creature-type",
            "a-real-bear-made-a-goblin-is-cast-for-the-cost-of-one",
            "a-real-hybrid-creature-made-a-goblin-is-offered-for-goblin-mana",
            "a-real-phyrexian-creature-made-a-goblin-is-offered-for-goblin-mana",
            "a-real-commander-made-a-goblin-is-cast-from-the-command-zone-for-goblin-mana",
            "a-real-commander-is-no-goblin-once-the-enchantment-is-gone",
            "a-real-creature-card-made-an-artifact-is-cast-as-though-it-had-flash",
            "a-real-face-down-spell-of-every-creature-type-takes-the-mana-for-elves",
            "a-real-permanent-spell-made-an-artifact-costs-one-less",
            "a-real-creature-card-in-a-graveyard-is-cast-as-the-artifact-of-the-turn",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FirstTurnsOnAnyTurn, "gx-core::trigger::cond"),
    (M::FirstTurnsEndEarly, "gx-core::trigger::cond"),
    (M::KeptIsTheGone, "gx-core::exec::library::scry"),
    (M::OneNameForARoom, "gx-view::chars::values"),
    (M::LostAreTheLiving, "gx-view::chars::scope::count::amount"),
    (M::GreatestPowerIsManaValue, "gx-compile::count::cda"),
    (M::DifferenceOneWay, "gx-compile::routine::arith"),
    (M::PowerStartsAtTheBase, "gx-compile::routine::arith"),
    (M::PlacedCountsAll, "gx-compile::routine::arith"),
    (M::MovedSumOfEveryOwner, "gx-compile::routine::mill_this_way"),
    (M::InTurnLeavesYouOut, "gx-compile::routine::each_object"),
    (M::EachObjectAnywhere, "gx-compile::routine::each_object"),
    (M::CycledXReadsZero, "gx-core::trigger::carry"),
    (M::MorphXReadsZero, "gx-core::trigger::carry"),
    (M::HeldEffectOnNothing, "gx-compile::effects"),
    (M::HeldGroupEmpty, "gx-compile::routine::delayed_trigger"),
    (M::AttachEachForced, "gx-compile::routine::attach"),
    (M::CreatedHostAskedOfOne, "gx-compile::routine::attach"),
    (M::RevealedTotalIsTheGreatest, "gx-compile::routine::results"),
    (M::CreatedTestIgnored, "gx-compile::routine::created"),
    (M::HeldHostEmpty, "gx-compile::routine::delayed_trigger"),
    (M::EventObjectSacrificedByAnyone, "gx-compile::routine::sacrifice"),
    (
        M::ActivationsLessThisOne,
        "gx-core::control::activate::costs::loyalty::tally",
    ),
    (
        M::CountedActivationsLimited,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::GivenAbilitiesShareACount,
        "gx-core::control::activate::costs::loyalty",
    ),
    (
        M::GivenAbilityLostAmongMany,
        "gx-core::control::activate::costs::grant",
    ),
    (M::AuraGoesToAnyPlayer, "gx-core::exec::attach"),
    (M::AuraGoesToAnyPlayer, "gx-core::exec"),
    (M::EveryTurnIsAnExtraTurn, "gx-core::act::tally::acts"),
    (M::AnyAbilityIsALoyaltyAbility, "gx-core::control::activate::stages"),
    (M::CrewedByThoseStillThere, "gx-core::facts"),
    (M::CrewedByIsOne, "gx-compile::routine::arith"),
    (M::DevouredOfAGoneOneIsNone, "gx-core::facts"),
    (M::DevouredIsOne, "gx-compile::routine::arith"),
    (M::SharedTypeCountsTheTypes, "gx-compile::routine::arith"),
    (M::ThisGameLeavesThisTurnOut, "gx-compile::routine::m1p_history"),
    (M::ThisGameForgetsOlderTurns, "gx-core::control::turn"),
    (M::GroupIfAsksForOne, "gx-compile::routine::flow::row"),
    (M::GroupIfAsksTheFirst, "gx-core::trigger::group"),
    (M::GroupManaUnread, "gx-core::trigger::program"),
    (M::GroupCastFromUnread, "gx-core::trigger::program"),
    (M::AttachedCountAsksNothing, "gx-core::trigger::carry"),
    (M::AttachedCountIsOne, "gx-core::trigger::carry"),
    (M::SurveilForgetsTheGone, "gx-core::exec::library::scry"),
    (M::DoorsCountRooms, "gx-state::facts"),
    (M::WouldBeSpellReadsPrinted, "gx-view::chars::trace"),
];
