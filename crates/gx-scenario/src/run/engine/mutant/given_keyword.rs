// group: GivenKeyword + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::given_keyword`: keywords and land types that an ability gives
//! (CR 613.1d, 613.1f): protection that keeps some Auras (CR 702.16n), or is from
//! each of the colours of an object (CR 702.16a, 105.2), prowess (CR 702.108a), every
//! basic land type (CR 305.7), and equip once each turn (CR 602.5b). Compiled in a debug build only.

group! {
    GivenKeyword;
    /// The protection an Aura gives removes that Aura (CR 702.16n).
    RemovesItsOwnAura,
    /// It keeps every other Aura too (CR 702.16c, 702.16n).
    KeepsOtherAuras,
    /// Given prowess is a word and triggers nothing (CR 702.108a).
    ProwessIsAWord,
    /// "Every basic land type" leaves the last one out (CR 305.7).
    BasicTypesButOne,
    /// "Only once each turn" of an equip ability is dropped (CR 602.5b).
    EquipAgain,
    /// "Each of its colours" is one of them alone (CR 702.16a, 105.2).
    OneOfItsColours,
    /// "Each of its colours" is every colour (CR 702.16a, 105.2).
    ColoursItLacks,
    /// "Your opponents" are those of the player who controls the protected permanent now (CR 702.16k).
    OpponentsOfItsController,
    /// A card to be cast is no spell of its caster yet, but one of its owner (CR 601.2a, 702.16k).
    SpellOfItsOwner,
    /// An ability is only its source's controller's, not its own controller's (CR 113.8, 702.16k).
    AbilityOfItsSourceAlone,
    /// Protection from a card type is from permanents alone (CR 702.16a).
    PermanentsAlone,
    /// It gives back the "hexproof from" of the face that the object lost before (CR 702.11e, 613.1f).
    GivenHexproofRestoresLost,
    /// An object that can't have a keyword has one that is given it later (CR 113.11).
    BarredGivenLater,
    /// What a spell would give an object that can't have it comes as the ban ends (CR 113.11).
    BarredWaits,
    /// "Can't have or gain" only takes the keyword away (CR 113.11).
    BarredOnlyLoses,
    /// Split second counts on a spell only when it is printed (CR 702.61a, 113.10).
    SplitSecondPrintedAlone,
    /// A given ward that costs life costs as much mana (CR 702.21a, 119.4).
    LifeWardCostsMana,
    /// What an object is given about its player does nothing (CR 113.10, 401.5).
    RuleOfThePlayerUnread,
    /// The keywords of a set of cards are those of the first card that has any (CR 611.3a).
    KeywordsOfOneCard,
    /// "In a graveyard" is in the first player's (CR 404.2, 611.3a).
    KeywordsOfOneGraveyard,
    /// The keywords that others have are those of the first of them that has any (CR 608.2h).
    KeywordsOfOnePermanent,
    /// An effect finds what the others print, not what they have (CR 613.1f).
    KeywordsFoundAsPrinted,
    /// An object has the keywords of every creature card in exile, not of those exiled with it (wrong, CR 607.2a).
    KeywordsOfAnyExiledCard,
    /// The keywords of the creature cards in a graveyard are not found by an effect (wrong, CR 611.2c).
    KeywordsOfPermanentsAlone,
    /// "Hexproof from" a card type that was given bars nothing (wrong, CR 702.11d).
    GrantedHexproofTypeUnread,
    /// A replacement effect that a permanent was given changes nothing (wrong, CR 113.10, 614.1a).
    GivenReplacementDropped,
    /// The exile in place of any way off the battlefield replaces its death alone (wrong, CR 614.1a).
    LeavesExiledAsItDies,
    /// A player with no commander has one with no colour (wrong, CR 903.4f).
    NoCommanderHasNoColour,
    /// The colour that the source of an ability chose is white (wrong, CR 607.2d).
    SourceColourIsWhite,
    /// An effect that keeps permanents from being targets keeps none (wrong, CR 115.1).
    TargetBanOfAnEffectUnread,
    /// "Your" in such an effect is the permanent's controller, not the spell's (wrong, CR 109.5).
    TargetBanIsItsObjects,
    /// `SET_SOURCE` loyalty-ability grants are unread (wrong, CR 606.2, 613.1f).
    GrantSourceLoyaltyUnread,
    /// `SET_TOP_LIBRARY` reads the bottom card of the library instead of the top (wrong, CR 401.5).
    GrantTopLibraryReadsBottom,
    /// `EXCLUDE_OWN_NAME` still copies keywords from opponents' creatures sharing the source's name.
    KeywordsOfOppIncludesOwnName,
    /// `PROT_COLOUR_ONLY` also copies protection from everything (wrong, CR 702.16a).
    ProtColourOnlyTakesEverything,
    /// `GrantKeywordsOf` ignores layer-6 dependencies on the objects it reads (wrong, CR 613.8a).
    KeywordsOfDepIgnored,
}

const OF_ITS_OWN: &str =
    "a-real-creature-of-another-player-cannot-be-the-target-of-its-own-controllers-spells-this-turn";
const FROM_TWO_COLOURS: &str = "a-real-spell-keeps-its-controllers-permanents-from-blue-and-black-spells-of-opponents-this-turn";
const RETURNED: &str = "a-real-returned-creature-is-exiled-instead-of-leaving-and-its-copy-is-not";
const OWN_RETURN: &str = "a-real-card-returned-by-its-own-ability-is-exiled-until-it-loses-the-ability";
const TAKEN_LAND: &str = "a-real-artifact-takes-a-land-that-is-exiled-instead-of-leaving-or-as-its-controller-leaves";
const FOR_A_SACRIFICE: &str = "a-real-enchantment-returns-a-card-for-a-sacrifice-and-it-is-exiled-as-it-dies";
const DIES_ALONE: &str = "a-real-creature-returned-with-an-ability-about-its-death-alone-goes-to-hand";
const TWICE: &str = "a-real-creature-given-an-ability-twice-is-exiled-once-and-makes-two-tokens";
const WEARER: &str = "a-real-equipment-prevents-all-damage-to-its-wearer-while-its-controller-has-the-life";
const AURAS: &str = "a-real-creature-gives-umbra-armor-to-each-aura-on-its-sides-permanents";
const CANNOT_LOSE: &str = "a-real-ability-that-a-player-cannot-lose-is-of-who-controls-its-permanent-now";
const WORN_CANNOT_LOSE: &str = "a-real-equipment-keeps-its-wearers-controller-in-the-game-while-it-is-attached";
const KEPT: &str =
    "a-real-permanent-with-protection-from-your-opponents-keeps-it-under-one-of-them";
const TWO: &str = "two-real-effects-of-two-players-protect-one-permanent-from-each-other-player";
const LEFT: &str = "a-real-protection-from-a-players-opponents-outlasts-that-player";
const OUTSIDE: &str =
    "a-real-protection-from-creatures-your-opponents-control-reaches-spells-exile-and-tokens";
const CARDS: &str =
    "a-real-protection-from-creatures-your-opponents-control-reaches-creature-cards";
const ABILITY: &str =
    "a-real-protection-from-a-player-stops-their-ability-of-another-players-permanent";
const PLAYER: &str = "a-real-player-with-protection-from-each-opponent-is-no-target-of-theirs";
const CASTER: &str = "a-real-protection-from-a-player-asks-who-casts-a-spell-and-not-who-owns-it";

const OWN: &str = "a-real-enchantment-protects-each-creature-from-each-of-its-own-colours";
const AMONG: &str =
    "a-real-creature-has-protection-from-each-colour-among-its-controllers-permanents";
const AMONG_AURA: &str =
    "a-real-auras-protection-from-the-colours-among-its-controllers-permanents-keeps-that-aura";
const RESOLVED: &str =
    "a-real-creature-gives-protection-from-the-colours-a-permanent-has-as-it-resolves";
const PALE: &str =
    "a-real-creature-gives-no-protection-for-a-permanent-that-became-colourless-first";
const BLOCK: &str = "two-real-red-creatures-cannot-block-each-other-under-a-real-enchantment";

const OUTLIVES: &str = "a-real-ban-on-flying-outlives-itself-for-a-spell-that-resolved-under-it";
const NEWER: &str = "a-real-ban-on-flying-holds-back-a-newer-aura-and-a-newer-counter";
const OF_TWO: &str = "a-real-ban-bars-one-of-two-keywords-a-spell-gives";
const SPLIT: &str = "a-real-ban-on-trample-splits-one-effect-on-every-creature";
const HIDE: &str = "a-real-ban-on-hexproof-takes-hexproof-from-a-colour-too";
const VENOM: &str = "a-real-ban-on-deathtouch-leaves-indestructible";
const YARDS: &str =
    "a-real-shapeshifter-has-the-keywords-of-creature-cards-in-every-graveyard";
const ATTACKER: &str =
    "a-real-attacker-gains-the-keywords-its-side-has-as-the-ability-resolves";
const GIVEN: &str = "a-real-attacker-gains-the-keywords-an-aura-gives-another";
const READ: &str = "a-real-ban-on-first-strike-comes-before-what-reads-first-strike";

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::KeepsOtherAuras, "protection-keeps-other-auras"),
    (
        M::OpponentsOfItsController,
        "granted-protection-from-its-controllers-opponents",
    ),
    (M::SpellOfItsOwner, "proposed-spell-is-its-owners"),
    (
        M::AbilityOfItsSourceAlone,
        "protection-from-a-player-asks-the-source-alone",
    ),
    (
        M::GivenHexproofRestoresLost,
        "granted-hexproof-restores-the-printed",
    ),
    (M::BarredGivenLater, "barred-keyword-given-later"),
    (
        M::BarredWaits,
        "barred-keyword-waits-for-the-end-of-the-ban",
    ),
    (M::SplitSecondPrintedAlone, "given-split-second-unread"),
    (M::LifeWardCostsMana, "granted-life-ward-costs-mana"),
    (M::RuleOfThePlayerUnread, "given-player-rule-unread"),
    (M::KeywordsOfOneCard, "keywords-of-one-card"),
    (M::KeywordsOfOneGraveyard, "keywords-of-one-graveyard"),
    (M::KeywordsOfOnePermanent, "keywords-of-one-permanent"),
    (M::KeywordsFoundAsPrinted, "keywords-found-as-printed"),
    (M::KeywordsOfAnyExiledCard, "keywords-of-any-exiled-card"),
    (M::KeywordsOfPermanentsAlone, "keywords-of-permanents-alone"),
    (M::GrantedHexproofTypeUnread, "granted-hexproof-type-unread"),
    (M::GivenReplacementDropped, "given-replacement-dropped"),
    (M::NoCommanderHasNoColour, "no-commander-has-no-colour"),
    (M::TargetBanOfAnEffectUnread, "target-ban-of-an-effect-unread"),
    (M::TargetBanIsItsObjects, "target-ban-of-an-effect-is-its-objects"),
    (M::GrantSourceLoyaltyUnread, "grant-source-loyalty-unread"),
    (M::GrantTopLibraryReadsBottom, "grant-top-library-reads-bottom"),
    (M::KeywordsOfOppIncludesOwnName, "keywords-of-opp-includes-own-name"),
    (M::ProtColourOnlyTakesEverything, "prot-colour-only-takes-everything"),
    (M::KeywordsOfDepIgnored, "keywords-of-dep-ignored"),
];

/// None is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RemovesItsOwnAura,
        &["702.16n"],
        &[
            "a-real-auras-protection-from-its-own-colour-removes-the-other-auras",
            "a-real-auras-protection-from-each-colour-leaves-every-aura",
            "a-real-auras-protection-from-the-chosen-colour-keeps-that-aura",
            "a-real-auras-protection-from-enchantments-keeps-that-aura",
        ],
    ),
    (
        M::KeepsOtherAuras,
        &["702.16n"],
        &[
            "a-real-auras-protection-from-its-own-colour-removes-the-other-auras",
            "two-real-auras-that-give-protection-from-their-colour-remove-each-other",
            "a-real-auras-protection-from-the-chosen-colour-keeps-that-aura",
            "a-real-auras-protection-from-enchantments-keeps-that-aura",
        ],
    ),
    (
        M::ProwessIsAWord,
        &["702.108a", "702.108b"],
        &[
            "a-real-legend-gives-prowess-to-its-controllers-other-creatures",
            "a-real-legends-allies-have-menace-and-prowess",
            "a-real-legend-gives-prowess-to-each-creature-of-its-controller",
            "a-real-equipment-gives-prowess-and-doubles-the-triggers-of-its-creature",
            "a-real-bestowed-merfolk-gives-prowess-and-has-it-as-a-creature",
        ],
    ),
    (
        M::BasicTypesButOne,
        &["305.7"],
        &[
            "a-real-enchantment-makes-lands-every-basic-land-type",
            "a-real-instant-makes-lands-every-basic-land-type-for-a-turn",
            "three-real-cards-make-lands-every-basic-land-type",
            "a-real-creature-alone-makes-lands-every-basic-land-type",
        ],
    ),
    (
        M::EquipAgain,
        &["602.5b"],
        &[
            "a-real-equip-ability-is-activated-once-each-turn",
            "two-real-equip-abilities-with-a-cost-are-activated-once-each-turn",
        ],
    ),
    (M::OneOfItsColours, &["702.16b"], &[OWN, RESOLVED]),
    (
        M::OpponentsOfItsController,
        &["702.16k"],
        &[KEPT, TWO, LEFT],
    ),
    (M::SpellOfItsOwner, &["702.16k"], &[CASTER]),
    (M::AbilityOfItsSourceAlone, &["702.16k"], &[ABILITY, PLAYER]),
    (M::PermanentsAlone, &["702.16b"], &[CARDS, OUTSIDE]),
    (
        M::GivenHexproofRestoresLost,
        &["702.11e"],
        &["a-real-hexproof-from-a-colour-does-not-bring-a-lost-one-back"],
    ),
    (
        M::ColoursItLacks,
        &["702.16b", "702.16f"],
        &[OWN, AMONG, AMONG_AURA, PALE, BLOCK],
    ),
    (M::BarredGivenLater, &["113.11"], &[NEWER, READ]),
    (
        M::BarredWaits,
        &["113.11"],
        &[OUTLIVES, OF_TWO, SPLIT, HIDE, VENOM],
    ),
    (
        M::BarredOnlyLoses,
        &["113.11"],
        &[OUTLIVES, NEWER, OF_TWO, SPLIT, HIDE, VENOM, READ],
    ),
    (
        M::SplitSecondPrintedAlone,
        &["702.61a"],
        &["a-real-creature-gives-split-second-to-its-controllers-instants-and-sorceries"],
    ),
    (
        M::LifeWardCostsMana,
        &["702.21a"],
        &["a-real-creature-gives-the-others-a-ward-that-costs-life"],
    ),
    (
        M::RuleOfThePlayerUnread,
        &["401.5"],
        &["a-real-equipment-lets-the-controller-of-its-creature-look-at-the-top-card"],
    ),
    (M::KeywordsOfOneCard, &["611.3a"], &[YARDS]),
    (M::KeywordsOfOneGraveyard, &["611.3a"], &[YARDS]),
    (
        M::GrantSourceLoyaltyUnread,
        &["606.2", "613.1f"],
        &["a-real-loyalty-sharing-walker-grants-loyalty-abilities-to-other-walkers"],
    ),
    (
        M::GrantTopLibraryReadsBottom,
        &["401.5", "613.1f"],
        &[
            "a-real-top-library-goblin-grants-activated-abilities-from-top",
            "a-real-top-library-artifact-creature-grants-activated-and-mana-abilities",
        ],
    ),
    (
        M::KeywordsOfOppIncludesOwnName,
        &["613.1f"],
        &["a-real-opponent-keyword-copier-gains-flying-and-colour-protection-only"],
    ),
    (
        M::ProtColourOnlyTakesEverything,
        &["613.1f"],
        &["a-real-opponent-keyword-copier-gains-flying-and-colour-protection-only"],
    ),
    (
        M::KeywordsOfDepIgnored,
        &["613.8a", "613.1f"],
        &["a-real-opponent-keyword-copier-depends-on-layer6-ability-removal"],
    ),
    (M::KeywordsOfOnePermanent, &["608.2h"], &[ATTACKER]),
    (M::KeywordsFoundAsPrinted, &["613.1f"], &[GIVEN]),
    (M::KeywordsOfAnyExiledCard, &["607.2a"], &["a-real-creature-has-the-keywords-of-each-card-exiled-with-it-while-it-is-that-object"]),
    (M::KeywordsOfPermanentsAlone, &["611.2c"], &["a-real-enchantment-gives-hexproof-from-a-card-type-out-of-a-graveyard"]),
    (M::GrantedHexproofTypeUnread, &["702.11d"], &["a-real-enchantment-gives-hexproof-from-a-card-type-out-of-a-graveyard", "a-real-creature-gives-its-side-the-keywords-it-has-as-each-combat-begins", "a-real-creature-gains-the-keywords-its-side-has-and-no-other-does", "a-real-creature-has-the-hexproof-and-protection-of-cards-exiled-with-a-blood-counter"]),
    (M::GivenReplacementDropped, &["614.6", "615.6", "702.89a", "104.3b"], &[RETURNED, OWN_RETURN, TAKEN_LAND, FOR_A_SACRIFICE, DIES_ALONE, TWICE, WEARER, AURAS, CANNOT_LOSE, WORN_CANNOT_LOSE]),
    (M::LeavesExiledAsItDies, &["614.6"], &[RETURNED, OWN_RETURN, TAKEN_LAND]),
    (M::SourceColourIsWhite, &["607.2d"], &["a-real-aura-sacrificed-gives-another-creature-protection-from-the-colour-it-chose"]),
    (M::NoCommanderHasNoColour, &["702.16b"], &["a-real-equipment-protects-from-the-colours-outside-its-controllers-commanders-identity"]),
    (M::TargetBanOfAnEffectUnread, &["611.2c"], &[OF_ITS_OWN, FROM_TWO_COLOURS]),
    (M::TargetBanIsItsObjects, &["611.2c"], &[OF_ITS_OWN]),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RemovesItsOwnAura, "gx-compile::granted_protection"),
    (M::KeepsOtherAuras, "gx-view::chars::protect"),
    (M::ProwessIsAWord, "gx-front::lower::grant"),
    (M::BasicTypesButOne, "gx-front::lower::cda"),
    (M::EquipAgain, "gx-compile::mech"),
    (M::OneOfItsColours, "gx-front::lower::mech"),
    (M::OpponentsOfItsController, "gx-view::chars::protect"),
    (M::SpellOfItsOwner, "gx-core::target"),
    (M::AbilityOfItsSourceAlone, "gx-view::chars::protect"),
    (M::PermanentsAlone, "gx-front::lower::mech"),
    (M::GivenHexproofRestoresLost, "gx-view::chars::granted"),
    (M::ColoursItLacks, "gx-front::lower::statics"),
    (M::BarredGivenLater, "gx-view::ce"),
    (M::BarredWaits, "gx-core::exec::effect::left_out"),
    (M::BarredOnlyLoses, "gx-compile::statics"),
    (M::SplitSecondPrintedAlone, "gx-core::control::priority"),
    (M::LifeWardCostsMana, "gx-core::trigger::keyword"),
    (M::RuleOfThePlayerUnread, "gx-core::control::player_rules"),
    (M::KeywordsOfOneCard, "gx-view::chars::granted::keywords_of"),
    (M::KeywordsOfOneGraveyard, "gx-view::chars::granted::keywords_of"),
    (M::KeywordsOfOnePermanent, "gx-core::exec::route"),
    (M::KeywordsFoundAsPrinted, "gx-view::chars::granted::keywords_of"),
    (M::KeywordsOfAnyExiledCard, "gx-view::chars::granted::keywords_of"),
    (M::KeywordsOfPermanentsAlone, "gx-view::chars::granted::keywords_of"),
    (M::GrantedHexproofTypeUnread, "gx-view::chars::granted"),
    (M::GivenReplacementDropped, "gx-view::repl_index::given"),
    (M::LeavesExiledAsItDies, "gx-compile::routine::m1p_zonerepl"),
    (M::NoCommanderHasNoColour, "gx-view::chars::chosen"),
    (M::SourceColourIsWhite, "gx-front::lower::effects"),
    (M::TargetBanOfAnEffectUnread, "gx-core::target::ban"),
    (M::TargetBanIsItsObjects, "gx-core::target::ban"),
    (M::GrantSourceLoyaltyUnread, "gx-view::chars::granted::of_set"),
    (M::GrantTopLibraryReadsBottom, "gx-view::chars::granted::of_set"),
    (M::KeywordsOfOppIncludesOwnName, "gx-view::chars::granted::keywords_of"),
    (M::ProtColourOnlyTakesEverything, "gx-view::chars::granted::keywords_of"),
    (M::KeywordsOfDepIgnored, "gx-view::chars::dep::keywords"),
];

/// The wrong-compile toggle a variant turns on while the oracle card table is built.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::KeepsOtherAuras
        | M::OpponentsOfItsController
        | M::SpellOfItsOwner
        | M::AbilityOfItsSourceAlone
        | M::GivenHexproofRestoresLost
        | M::BarredGivenLater
        | M::BarredWaits
        | M::SplitSecondPrintedAlone
        | M::LifeWardCostsMana
        | M::RuleOfThePlayerUnread
        | M::KeywordsOfOneCard
        | M::KeywordsOfOneGraveyard
        | M::KeywordsOfOnePermanent
        | M::KeywordsFoundAsPrinted
        | M::KeywordsOfAnyExiledCard
        | M::KeywordsOfPermanentsAlone
        | M::GrantedHexproofTypeUnread
        | M::GivenReplacementDropped
        | M::NoCommanderHasNoColour
        | M::TargetBanOfAnEffectUnread
        | M::TargetBanIsItsObjects
        | M::GrantSourceLoyaltyUnread
        | M::GrantTopLibraryReadsBottom
        | M::KeywordsOfOppIncludesOwnName
        | M::ProtColourOnlyTakesEverything
        | M::KeywordsOfDepIgnored => None,
        M::SourceColourIsWhite => Some("source-colour-is-white"),
        M::LeavesExiledAsItDies => Some("leaves-exiled-as-it-dies"),
        M::RemovesItsOwnAura => Some("protection-removes-its-own-aura"),
        M::PermanentsAlone => Some("protection-from-permanents-alone"),
        M::ProwessIsAWord => Some("granted-prowess-is-a-word"),
        M::BasicTypesButOne => Some("every-basic-land-type-but-one"),
        M::EquipAgain => Some("equip-again-this-turn"),
        M::OneOfItsColours => Some("protection-from-one-of-its-colours"),
        M::ColoursItLacks => Some("protection-from-colours-it-lacks"),
        M::BarredOnlyLoses => Some("cant-have-only-loses"),
    }
}
