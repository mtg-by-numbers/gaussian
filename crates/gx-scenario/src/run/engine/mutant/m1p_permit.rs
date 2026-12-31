//! `gx-scenario::run::engine::mutant::m1p_permit`: the wrong engines of the
//! M1P-4 lane (CR 401.5, 601.3, 118.9, 305.2). Both are engine points: a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`,
//! turned on for each engine call (docs/hld/16-scenarios.md, "Engine points").

use super::hooks::Hooks;

group! {
    M1pPermit;
    /// A cost that a rule gives rather than a spell's mana cost is never listed or offered (CR 118.9). Engine point
    /// `given-cost-not-listed` in `gx-core::control::cast::origin::alt_cast`.
    GivenCostNotListed,
    /// A cost that a rule gives once each turn is there for a second spell (CR 118.9). Engine point
    /// `given-cost-use-unspent` in `gx-core::control::cast::origin::ruled`.
    GivenCostUseUnspent,
    /// A cost that a rule gives for spells cast from one zone is given for those of every zone (CR 601.2a). Engine
    /// point `given-cost-zone-unread` in `gx-core::control::cast::origin::top_permit`.
    GivenCostZoneUnread,
    /// The X of a mana cost that is not paid is announced where an additional cost or the card's own alternative
    /// cost reads it (CR 107.3b). Engine point `given-cost-announces-x` in `gx-core::control::cast::announce`.
    GivenCostAnnouncesX,
    /// The seat that may look at the top card of its library shows it to every
    /// seat, not that seat alone (CR 401.5). Engine point
    /// `permit-top-looked-by-all` in `gx-core::control::cast::origin::top_permit`.
    TopLookedByAll,
    /// The top card of the library is offered for a cast whatever the
    /// permission's filter says of it (CR 601.3). Engine point
    /// `permit-top-ignores-filter` in `gx-core::control::cast::origin::top_permit`.
    TopIgnoresFilter,
    /// A free cast from the hand keeps its mana cost, so the permission frees
    /// nothing (CR 118.9). Engine point `permit-free-keeps-cost`.
    FreeKeepsCost,
    /// The allowance a graveyard cast spends is never recorded, so a second
    /// spell of the same type is offered (CR 601.3). Engine point
    /// `permit-grave-type-unspent`.
    GraveTypeUnspent,
    /// The land a graveyard permission gives is never recorded as spent, so a
    /// second graveyard land is offered (CR 305.2). Engine point
    /// `permit-grave-land-unspent` in
    /// `gx-core::control::cast::origin::top_permit::lands`.
    GraveLandUnspent,
    /// A graveyard land is offered whatever the land permission's filter says
    /// of it (CR 305.1, 601.3). Engine point `permit-yard-land-ignores-filter`
    /// in `gx-core::control::cast::origin::top_permit::lands`.
    YardLandIgnoresFilter,
    /// Mana of any type pays only the types of the cost (CR 609.4b). Engine
    /// point `permit-any-mana-ignored`.
    AnyManaIgnored,
    /// Mana of any type changes the cost itself, so that a reduction of generic mana takes a coloured
    /// symbol away (CR 609.4b, 118.7a, 601.2f). Engine point `any-mana-changes-the-cost`.
    AnyManaChangesTheCost,
    /// A rule for one kind of spell is asked of the front of the card, whatever face is cast (CR 609.4b,
    /// 716.3a). Engine point `any-mana-asks-the-front`.
    AnyManaAsksTheFront,
    /// A card exiled with delve, an artifact tapped for improvise or a creature of another colour tapped for
    /// convoke pays a coloured symbol that any mana pays (CR 609.4b, 702.51a, 702.66a, 702.126a). Engine
    /// point `help-pays-a-coloured-symbol` in `gx-core::mana::any`.
    HelpPaysAColouredSymbol,
    /// A permission to cast spells from the top also offers the land on top as
    /// a land play (CR 305.1, 305.9). Engine point
    /// `permit-top-land-ignores-cast-only` in
    /// `gx-core::control::cast::origin::top_permit::lands`.
    TopLandIgnoresCastOnly,
    /// A creature spell cast from the top gains the permission's haste whether
    /// or not the permission that offered the cast grants it (CR 611.2c).
    /// Engine point `top-grant-ignores-mode` in `gx-core::control::cast::price`.
    TopGrantIgnoresMode,
    /// The haste a top cast was granted is not read, so the permanent is
    /// summoning sick (CR 611.2c). Engine point `top-haste-ignored` in
    /// `gx-core::mana::rider`.
    TopHasteIgnored,
    /// A prototyped spell isn't offered by a permission that gives the spell haste (wrong, CR 601.3e,
    /// 719.3). Engine point `granting-permit-skips-the-prototype` in
    /// `gx-core::control::cast::origin::top_permit::faces`.
    GrantingPermitSkipsThePrototype,
    /// Of a permission's haste until end of turn and mana's haste for good only the first counts (wrong,
    /// CR 106.6, 611.2c). Engine point `mana-rider-first-row` in `gx-core::mana::rider`.
    ManaRiderFirstRow,
    /// The use a once-each-turn cast spends is never recorded, so a second
    /// spell the same turn is offered (CR 118.9, 601.3). Engine point
    /// `limited-permit-never-burned` in
    /// `gx-core::control::cast::origin::top_permit::each_turn`.
    LimitedNeverBurned,
    /// A once-each-turn permission does not know how a card came to the graveyard (CR 404.1). Engine point
    /// `limited-permit-forgets-the-arrival` in `gx-core::control::cast::origin::top_permit`.
    LimitedForgetsTheArrival,
    /// Its one use is spent on a spell and a land may still be played (CR 601.3). Engine point
    /// `limited-land-after-its-use` in `gx-core::control::cast::origin::top_permit::lands`.
    LimitedLandAfterItsUse,
    /// A land that two permissions cover uses up the first, and the player is not asked (CR 601.3). Engine
    /// point `land-permission-not-asked` in `gx-core::control::cast::origin::top_permit::lands`.
    LandPermissionNotAsked,
    /// The plays of a land that two permissions cover are told as one: an encoded action, a search edge and
    /// the wire have the same for both (CR 601.3). Engine point `land-permissions-told-as-one` in
    /// `gx-core::legal::operand`.
    LandPermissionsToldAsOne,
    /// Where permissions that differ cover one card the first is used and the
    /// player is not asked (CR 601.2a). Engine point `permission-not-asked` in
    /// `gx-core::control::cast::origin::top_permit::each_turn`.
    PermissionNotAsked,
    /// A once-each-turn permission limited to its controller's turns is
    /// offered on every turn (CR 601.3). Engine point
    /// `limited-permit-any-turn` in
    /// `gx-core::control::cast::origin::top_permit::each_turn`.
    LimitedAnyTurn,
    /// A permission for any number of spells counts each cast as the use of a
    /// once-each-turn one (CR 601.3). Engine point `unlimited-permit-burned` in
    /// `gx-core::control::cast::origin::top_permit::each_turn`.
    UnlimitedBurned,
    /// A cast from the top under an any-type permission is listed without its
    /// hybrid and Phyrexian symbols (CR 609.4b, 107.4e). Engine point
    /// `permit-top-skips-flex`.
    TopSkipsFlex,
    /// Mana of any colour pays {C} too (CR 609.4b). Engine point
    /// `any-colour-pays-colourless` in `gx-core::control::cast::origin::spend`.
    AnyColourPaysColourless,
    /// A permission lists a card's printed face alone: no half, back face, Adventure or fused
    /// spell (CR 709.3, 712.8b, 716.3, 702.102a). Engine point `play-permit-lists-the-printed-face`.
    PermitListsPrintedFace,
    /// A permission is asked about the printed face, not the face the spell would have (CR
    /// 601.3e). Engine point `play-permit-asks-the-printed-face`.
    PermitAsksPrintedFace,
    /// The top card of the library is offered fused (CR 702.102a). Engine point
    /// `top-permit-offers-fused`.
    TopOffersFused,
    /// A permission to cast from another zone lets the card be cast for its mana cost alone, not for an
    /// alternative cost of its own (CR 118.9). Engine point `permit-leaves-the-mana-cost-alone`.
    PermitLeavesManaCostAlone,
    /// A card with bestow is cast bestowed without paying too, by a permission to cast without
    /// paying the mana cost (CR 118.9a, 702.103a broken).
    FreeCastTakesASecondCost,
    /// A rule for one spell of each permanent type from the graveyard lists the printed face alone
    /// (CR 709.3, 712.8b). Engine point `grave-type-lists-the-printed-face`.
    GraveTypeListsPrintedFace,
    /// An effect that permits a cast from a graveyard offers the aftermath half alone (CR 709.3,
    /// 702.127a). Engine point `aftermath-hides-the-first-half`.
    AftermathHidesTheFirstHalf,
    /// A land card with an Adventure is never cast by a permission over cards in exile or a graveyard (CR
    /// 716.3 broken). Engine point `land-hides-its-adventure`.
    LandHidesItsAdventure,
    /// "You may play cards exiled with this" lets its player play every card in exile (CR 607.2a broken).
    ExileRuleIgnoresLink,
    /// A temporary exile play rule reads the source slot's live incarnation instead of the
    /// recorded source object (wrong, CR 607.2a).
    ExileRuleSeatUsesLiveIncarnation,
    /// A permission over the cards in exile with a counter covers those without one (CR 611.3a broken).
    ExileRuleIgnoresFilter,
    /// "During your turn" holds in every turn (CR 611.3a broken).
    ExileRuleAnyTurn,
    /// A permission to cast spells from exile plays a land too (CR 601.1a broken).
    ExileRuleCastsLands,
    /// A cast from exile takes the mana its cost names though mana of any type may be spent (CR 609.4b broken).
    ExileRuleOwnMana,
    /// "As though they had flash" gives an exiled card no other time to be cast (CR 601.3b broken).
    ExileRuleNoFlash,
    /// A spell cast by a permission with a rider enters as any other (CR 614.1c broken). Engine point
    /// `permit-enters-forgotten` in `gx-core::control::cast::price`.
    PermitEntersForgotten,
    /// "As though it had flash" gives a spell cast from the top of the library no other time (CR 601.3e broken).
    /// Engine point `top-permit-no-flash` in `gx-core::control::cast::origin::top_permit::each_turn`.
    TopPermitNoFlash,
    /// The number of objects a permission's filter compares with is taken for 0 (CR 601.3). Engine point
    /// `permit-count-reads-zero` in `gx-core::control::cast::origin::top_permit`.
    PermitCountReadsZero,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::GivenCostNotListed, "given-cost-not-listed"),
    (M::GivenCostUseUnspent, "given-cost-use-unspent"),
    (M::GivenCostZoneUnread, "given-cost-zone-unread"),
    (M::GivenCostAnnouncesX, "given-cost-announces-x"),
    (M::TopLookedByAll, "permit-top-looked-by-all"),
    (M::TopIgnoresFilter, "permit-top-ignores-filter"),
    (M::FreeKeepsCost, "permit-free-keeps-cost"),
    (M::GraveTypeUnspent, "permit-grave-type-unspent"),
    (M::GraveLandUnspent, "permit-grave-land-unspent"),
    (M::YardLandIgnoresFilter, "permit-yard-land-ignores-filter"),
    (M::TopLandIgnoresCastOnly, "permit-top-land-ignores-cast-only"),
    (M::AnyManaIgnored, "permit-any-mana-ignored"),
    (M::AnyManaChangesTheCost, "any-mana-changes-the-cost"),
    (M::AnyManaAsksTheFront, "any-mana-asks-the-front"),
    (M::HelpPaysAColouredSymbol, "help-pays-a-coloured-symbol"),
    (M::TopGrantIgnoresMode, "top-grant-ignores-mode"),
    (M::TopHasteIgnored, "top-haste-ignored"),
    (M::GrantingPermitSkipsThePrototype, "granting-permit-skips-the-prototype"),
    (M::ManaRiderFirstRow, "mana-rider-first-row"),
    (M::TopSkipsFlex, "permit-top-skips-flex"),
    (M::LimitedNeverBurned, "limited-permit-never-burned"),
    (M::LimitedForgetsTheArrival, "limited-permit-forgets-the-arrival"),
    (M::LimitedLandAfterItsUse, "limited-land-after-its-use"),
    (M::LandPermissionNotAsked, "land-permission-not-asked"),
    (M::LandPermissionsToldAsOne, "land-permissions-told-as-one"),
    (M::LimitedAnyTurn, "limited-permit-any-turn"),
    (M::PermissionNotAsked, "permission-not-asked"),
    (M::UnlimitedBurned, "unlimited-permit-burned"),
    (M::AnyColourPaysColourless, "any-colour-pays-colourless"),
    (M::PermitListsPrintedFace, "play-permit-lists-the-printed-face"),
    (M::PermitAsksPrintedFace, "play-permit-asks-the-printed-face"),
    (M::TopOffersFused, "top-permit-offers-fused"),
    (M::PermitLeavesManaCostAlone, "permit-leaves-the-mana-cost-alone"),
    (M::FreeCastTakesASecondCost, "free-cast-takes-a-second-cost"),
    (M::GraveTypeListsPrintedFace, "grave-type-lists-the-printed-face"),
    (M::AftermathHidesTheFirstHalf, "aftermath-hides-the-first-half"),
    (M::LandHidesItsAdventure, "land-hides-its-adventure"),
    (M::ExileRuleIgnoresLink, "exile-rule-ignores-link"),
    (
        M::ExileRuleSeatUsesLiveIncarnation,
        "exile-rule-seat-uses-live-incarnation",
    ),
    (M::ExileRuleIgnoresFilter, "exile-rule-ignores-filter"),
    (M::ExileRuleAnyTurn, "exile-rule-any-turn"),
    (M::ExileRuleCastsLands, "exile-rule-casts-lands"),
    (M::ExileRuleOwnMana, "exile-rule-own-mana"),
    (M::ExileRuleNoFlash, "exile-rule-no-flash"),
    (M::PermitEntersForgotten, "permit-enters-forgotten"),
    (M::TopPermitNoFlash, "top-permit-no-flash"),
    (M::PermitCountReadsZero, "permit-count-reads-zero"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GivenCostNotListed,
        &["118.9"],
        &[
            "a-real-permanent-lets-its-player-pay-one-mana-of-each-color-for-any-spell",
            "a-real-permanent-makes-zombie-creature-spells-cost-nothing",
        ],
    ),
    (
        M::GivenCostUseUnspent,
        &["118.9"],
        &[
            "a-real-creature-lets-one-enchantment-spell-a-turn-be-cast-for-life",
            "a-real-artifact-lets-one-colorless-spell-a-turn-be-cast-from-the-hand-for-nothing",
        ],
    ),
    (
        M::GivenCostZoneUnread,
        &["601.2a"],
        &["a-cost-that-a-real-artifact-gives-for-spells-from-the-hand-is-not-for-the-library"],
    ),
    (
        M::GivenCostAnnouncesX,
        &["107.3b"],
        &[
            "the-x-of-a-mana-cost-that-is-not-paid-is-0-in-an-additional-cost-in-life",
            "the-x-of-a-mana-cost-that-is-not-paid-is-0-where-the-cards-own-other-cost-reads-it",
        ],
    ),
    (
        M::PermitCountReadsZero,
        &["611.3a"],
        &["a-real-pass-casts-for-nothing-what-its-creatures-reach"],
    ),
    (
        M::ExileRuleSeatUsesLiveIncarnation,
        &["607.2a"],
        &["a-real-vessel-exiles-seven-each-and-bars-playing-from-hand-until-your-next-turn"],
    ),
    (
        M::PermitEntersForgotten,
        &["122.1h"],
        &["a-real-the-artifact-creature-cast-from-the-graveyard-has-a-finality-counter"],
    ),
    (
        M::PermitEntersForgotten,
        &["614.1c"],
        &["a-real-an-artifact-cast-from-the-graveyard-enters-tapped"],
    ),
    (
        M::TopLookedByAll,
        &["401.5"],
        &["look-at-the-top-card-of-your-library"],
    ),
    (
        M::TopIgnoresFilter,
        &["601.3"],
        &["cast-creatures-from-the-top-of-your-library"],
    ),
    (
        M::FreeKeepsCost,
        &["118.8"],
        &["cast-spells-from-your-hand-without-paying-their-mana-costs"],
    ),
    (
        M::GraveTypeUnspent,
        &["601.3"],
        &["a-land-and-a-spell-of-each-type-from-your-graveyard"],
    ),
    (
        M::GraveLandUnspent,
        &["305.2"],
        &[
            "a-graveyard-land-permission-gives-one-land-each-turn",
            "a-graveyard-land-that-is-another-type-spends-the-permission",
        ],
    ),
    (
        M::YardLandIgnoresFilter,
        &["305.1"],
        &["play-lands-from-your-graveyard"],
    ),
    (
        M::TopLandIgnoresCastOnly,
        &["601.3b"],
        &["a-cast-permission-from-the-top-does-not-offer-a-land-play"],
    ),
    (
        M::AnyManaIgnored,
        &["609.4b"],
        &[
            "spend-mana-of-any-type-on-spells-cast-from-the-top",
            "mana-a-tapped-creature-gives-pays-as-any-type-for-a-convoke-spell",
            "mana-of-any-type-pays-for-a-mode-with-a-cost-of-its-own",
            "mana-of-any-type-casts-a-creature-card-once-a-turn-from-the-graveyard",
            "mana-of-any-type-casts-a-creature-card-under-a-graveyard-rule",
            "mana-of-any-type-pays-a-disturb-cost",
            "mana-of-any-type-pays-a-kicker",
            "mana-of-any-type-pays-an-escape-cost",
            "mana-of-any-type-pays-for-a-higher-x",
            "mana-of-any-type-pays-for-a-higher-x-of-an-exiled-card",
            "two-mana-of-any-type-pay-two-coloured-symbols-that-a-reduction-leaves",
            "a-real-evoke-card-in-a-hand-is-cast-for-its-evoke-cost-with-mana-of-any-type",
            "a-real-evoke-spell-cast-with-mana-of-any-type-is-cast-for-its-evoke-cost-when-that-is-chosen",
            "a-real-evoke-spell-cast-with-mana-of-any-type-is-cast-for-its-mana-cost-when-that-is-chosen",
            "a-real-kicked-spell-is-offered-for-a-target-that-its-kicker-paid-with-mana-of-any-color-gives-it",
        ],
    ),
    (
        M::AnyManaChangesTheCost,
        &["601.2f"],
        &["one-mana-is-too-little-for-two-coloured-symbols-though-any-type-pays-and-spells-cost-less"],
    ),
    (
        M::AnyManaAsksTheFront,
        &["609.4b"],
        &[
            "mana-of-any-type-for-creature-spells-does-not-pay-for-an-adventure",
            "a-real-permission-for-creature-spells-does-not-pay-for-an-instant-half",
            "a-real-permission-for-creature-spells-reads-the-face-that-is-cast",
            "a-real-permission-for-creature-spells-leaves-an-instant-half-its-own-cost",
        ],
    ),
    (
        M::HelpPaysAColouredSymbol,
        &["702.51a", "702.66a", "702.126a"],
        &[
            "a-card-exiled-with-delve-pays-no-coloured-symbol-though-any-mana-does",
            "a-creature-of-another-colour-pays-no-coloured-symbol-though-any-mana-does",
            "an-artifact-tapped-for-improvise-pays-no-coloured-symbol-though-any-mana-does",
            "creatures-of-another-colour-pay-for-x-and-one-mana-of-any-type-for-the-symbol",
        ],
    ),
    (
        M::TopGrantIgnoresMode,
        &["400.7"],
        &["a-spell-cast-from-the-top-gains-haste-until-end-of-turn"],
    ),
    (
        M::TopHasteIgnored,
        &["400.7"],
        &["a-spell-cast-from-the-top-gains-haste-until-end-of-turn"],
    ),
    (
        M::GrantingPermitSkipsThePrototype,
        &["601.3e"],
        &["a-prototyped-spell-cast-from-the-top-gains-haste-and-its-copy-none"],
    ),
    (
        M::ManaRiderFirstRow,
        &["106.6"],
        &["haste-of-a-permission-and-haste-of-mana-both-count"],
    ),
    (
        M::TopSkipsFlex,
        &["609.4b"],
        &["a-hybrid-symbol-is-still-paid-with-mana-of-any-type-from-the-top"],
    ),
    (
        M::LimitedForgetsTheArrival,
        &["611.3d", "601.1a"],
        &[
            "a-real-permission-for-creature-cards-put-into-the-graveyard-this-turn-but-not-from-the-battlefield",
            "a-real-permission-for-a-milled-card-is-one-use-for-a-land-or-a-spell",
        ],
    ),
    (
        M::LimitedLandAfterItsUse,
        &["601.1a"],
        &["a-real-permission-for-a-milled-card-spent-on-a-spell-plays-no-land"],
    ),
    (
        M::LandPermissionsToldAsOne,
        &["601.1a"],
        &[
            "a-real-player-uses-up-the-permission-for-milled-cards-with-a-land",
            "a-real-player-uses-up-the-land-of-the-other-permission-and-keeps-that-for-milled-cards",
        ],
    ),
    (
        M::LandPermissionNotAsked,
        &["601.1a"],
        &[
            "a-real-player-uses-up-the-permission-for-milled-cards-with-a-land",
            "a-real-player-uses-up-the-land-of-the-other-permission-and-keeps-that-for-milled-cards",
        ],
    ),
    (
        M::LimitedNeverBurned,
        &["601.3"],
        &[
            "one-spell-each-turn-from-your-graveyard",
            "a-free-once-each-turn-cast-pays-no-mana",
            "a-once-each-turn-cast-from-the-top-and-from-the-hand",
            "a-second-source-gives-a-second-use-of-a-once-each-turn-cast",
            "a-source-that-leaves-and-returns-gives-a-new-use-of-a-once-each-turn-cast",
            "a-once-each-turn-cast-is-free-again-next-turn",
            "a-reversed-once-each-turn-cast-gives-the-use-back",
        ],
    ),
    (
        M::UnlimitedBurned,
        &["116.2a"],
        &["a-real-permission-covers-lands-and-one-kind-of-spell-in-the-graveyard"],
    ),
    (
        M::LimitedAnyTurn,
        &["601.3"],
        &[
            "a-your-turn-permission-is-not-offered-on-an-opponents-turn",
            "a-once-during-each-of-your-turns-free-cast-is-not-offered-on-another-turn",
        ],
    ),
    (
        M::PermissionNotAsked,
        &["601.3"],
        &[
            "a-real-permission-is-named-before-a-graveyard-cast-and-the-other-stays",
            "a-real-permission-is-named-before-a-cast-from-the-top",
            "a-real-permission-is-named-before-a-free-cast-from-the-hand",
        ],
    ),
    (
        M::AnyColourPaysColourless,
        &["609.4b"],
        &[
            "any-colour-does-not-pay-colourless-from-the-top",
            "any-colour-does-not-pay-colourless-from-exile",
        ],
    ),
    (
        M::PermitListsPrintedFace,
        &["601.3e", "702.102a"],
        &[
            "a-once-each-turn-free-cast-is-of-one-half-of-a-card",
            "a-real-adventure-is-cast-from-the-hand-without-paying-its-mana-cost",
            "a-real-back-face-is-cast-from-the-hand-without-paying-its-mana-cost",
            "a-real-fused-spell-is-cast-from-the-hand-without-paying-its-mana-cost",
            "a-real-half-is-cast-from-the-hand-without-paying-its-mana-cost",
            "a-real-sorcery-lets-every-face-be-cast-from-the-graveyard-this-turn",
            "a-real-top-card-is-cast-as-a-half-and-never-fused",
            "a-real-top-card-is-cast-as-the-face-the-permission-names",
        ],
    ),
    (
        M::PermitAsksPrintedFace,
        &["601.3e"],
        &["a-real-top-card-is-cast-as-the-face-the-permission-names"],
    ),
    (
        M::TopOffersFused,
        &["702.102a"],
        &["a-real-top-card-is-cast-as-a-half-and-never-fused"],
    ),
    (
        M::PermitLeavesManaCostAlone,
        &["702.74a"],
        &[
            "a-real-evoke-card-is-cast-for-its-evoke-cost-by-a-spell-that-opens-the-graveyard",
            "a-real-evoke-card-is-cast-for-its-evoke-cost-by-the-rule-for-each-permanent-type",
            "a-real-evoke-card-is-cast-from-the-graveyard-for-its-evoke-cost-alone",
            "a-real-evoke-card-is-cast-from-the-top-of-the-library-for-its-evoke-cost-alone",
        ],
    ),
    (
        M::PermitLeavesManaCostAlone,
        &["118.9"],
        &[
            "the-copy-of-a-real-prepare-spell-is-cast-for-nothing-as-a-real-ship-lets-it",
            "the-copy-of-a-prepare-spell-is-cast-for-five-colours-as-a-real-artifact-lets-it",
        ],
    ),
    (
        M::PermitLeavesManaCostAlone,
        &["702.190a"],
        &["a-real-sneak-card-is-cast-from-the-graveyard-in-the-declare-blockers-step"],
    ),
    (
        M::PermitListsPrintedFace,
        &["702.103a", "702.103e"],
        &[
            "a-real-bestow-card-on-top-of-the-library-is-cast-bestowed",
            "a-real-bestowed-spell-from-the-top-of-the-library-enters-as-a-creature-when-its-target-has-left",
        ],
    ),
    (
        M::FreeCastTakesASecondCost,
        &["702.103a"],
        &[
            "a-real-bestow-card-is-not-bestowed-for-nothing",
            "a-real-airbent-bestow-card-is-cast-as-the-creature-alone",
            "a-real-card-with-bestow-is-not-cast-bestowed-without-paying",
            "a-once-each-turn-free-cast-is-not-bestowed",
        ],
    ),
    (
        M::GraveTypeListsPrintedFace,
        &["601.3e", "702.103a"],
        &[
            "a-real-card-with-bestow-is-cast-bestowed-from-the-graveyard",
            "a-real-room-is-cast-from-the-graveyard-as-either-half",
            "a-real-back-face-is-cast-from-the-graveyard-as-its-own-type",
            "a-real-prototype-card-is-cast-prototyped-from-the-graveyard",
        ],
    ),
    (
        M::LandHidesItsAdventure,
        &["601.3e"],
        &["a-real-land-is-cast-as-its-adventure-by-an-effect-that-lets-spells-be-cast"],
    ),
    (
        M::AftermathHidesTheFirstHalf,
        &["601.3e", "702.127a"],
        &[
            "a-once-each-turn-rule-for-the-graveyard-covers-both-halves-of-an-aftermath-card",
            "a-real-aftermath-card-is-cast-as-the-half-of-few-enough-mana-value",
        ],
    ),
    (M::ExileRuleIgnoresLink, &["607.2a"], &["a-real-specters-permission-is-over-the-cards-it-exiled-and-ends-as-it-leaves"]),
    (M::ExileRuleIgnoresFilter, &["611.3a"], &["a-real-hoarder-plays-cards-of-others-with-its-counters-whoever-put-them-there", "a-real-frog-plays-the-cards-its-player-owns-with-a-croak-counter"]),
    (M::ExileRuleAnyTurn, &["611.3a"], &["a-real-rogue-casts-the-exiled-card-of-another-player-as-though-it-had-flash"]),
    (M::ExileRuleCastsLands, &["601.1a"], &["a-real-permission-to-cast-exiled-spells-plays-no-land-and-holds-in-any-turn"]),
    (M::ExileRuleOwnMana, &["609.4b"], &["a-real-rogue-casts-the-exiled-card-of-another-player-as-though-it-had-flash", "a-real-hoarder-plays-cards-of-others-with-its-counters-whoever-put-them-there", "a-real-thief-casts-the-exiled-card-only-while-seven-cards-are-in-the-graveyard"]),
    (M::ExileRuleNoFlash, &["601.3b"], &["a-real-rogue-casts-the-exiled-card-of-another-player-as-though-it-had-flash"]),
    (M::TopPermitNoFlash, &["601.3b"], &["a-real-djinn-casts-a-sorcery-from-the-top-in-another-players-turn", "a-real-djinn-asks-no-more-for-a-top-card-that-sells-its-own-flash"]),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GivenCostNotListed, "gx-core::control::cast::origin::alt_cast"),
    (M::GivenCostUseUnspent, "gx-core::control::cast::origin::ruled"),
    (M::GivenCostZoneUnread, "gx-core::control::cast::origin::top_permit"),
    (M::GivenCostAnnouncesX, "gx-core::control::cast::announce"),
    (M::TopLookedByAll, "gx-core::control::cast::origin"),
    (M::TopIgnoresFilter, "gx-core::control::cast::origin"),
    (M::FreeKeepsCost, "gx-core::control::cast::origin"),
    (M::GraveTypeUnspent, "gx-core::control::cast::origin"),
    (M::AnyManaIgnored, "gx-core::control::cast::origin"),
    (M::TopGrantIgnoresMode, "gx-core::control::cast::origin"),
    (M::TopHasteIgnored, "gx-core::mana::rider"),
    (M::GrantingPermitSkipsThePrototype, "gx-core::control::cast::origin"),
    (M::ManaRiderFirstRow, "gx-core::mana::rider"),
    (M::TopSkipsFlex, "gx-core::control::cast::origin"),
    (M::LimitedNeverBurned, "gx-core::control::cast::origin"),
    (M::LimitedForgetsTheArrival, "gx-core::control::cast::origin::top_permit"),
    (M::LimitedLandAfterItsUse, "gx-core::control::cast::origin::top_permit::lands"),
    (M::LandPermissionNotAsked, "gx-core::control::cast::origin::top_permit::lands"),
    (M::LandPermissionsToldAsOne, "gx-core::legal::operand"),
    (M::LimitedAnyTurn, "gx-core::control::cast::origin"),
    (M::PermissionNotAsked, "gx-core::control::cast::origin"),
    (M::AnyColourPaysColourless, "gx-core::control::cast::origin"),
    (M::PermitListsPrintedFace, "gx-core::control::cast::origin"),
    (M::PermitAsksPrintedFace, "gx-core::control::cast::origin"),
    (M::TopOffersFused, "gx-core::control::cast::origin"),
    (M::PermitLeavesManaCostAlone, "gx-core::control::cast::origin"),
    (M::FreeCastTakesASecondCost, "gx-core::control::cast::origin"),
    (M::GraveTypeListsPrintedFace, "gx-core::control::cast::origin"),
    (M::AftermathHidesTheFirstHalf, "gx-core::control::cast::faces"),
    (M::LandHidesItsAdventure, "gx-core::control::cast::origin::faced"),
    (M::ExileRuleIgnoresLink, "gx-core::control::cast::origin::exile_rule"),
    (
        M::ExileRuleSeatUsesLiveIncarnation,
        "gx-core::control::cast::origin::exile_rule",
    ),
    (M::ExileRuleIgnoresFilter, "gx-core::control::cast::origin::exile_rule"),
    (M::ExileRuleAnyTurn, "gx-core::control::cast::origin::exile_rule"),
    (M::ExileRuleCastsLands, "gx-core::control::cast::origin::exile_rule"),
    (M::ExileRuleOwnMana, "gx-core::control::cast::origin::exile_rule"),
    (M::ExileRuleNoFlash, "gx-core::control::cast::origin::exile_rule"),
    (M::TopPermitNoFlash, "gx-core::control::cast::origin::top_permit::each_turn"),
    (M::PermitCountReadsZero, "gx-core::control::cast::origin::top_permit"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
