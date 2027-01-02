// group: CrCompileManifest + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_manifest`: wrong compiles of
//! manifest, cloak and manifest dread (CR 701.40a, 701.40e, 608.2h) and of a
//! read pick (CR 608.2c), each a
//! branch in `gx-compile` behind `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompileManifest;
    /// The ability's controller manifests, not the player the card names
    /// (wrong, CR 701.40a).
    ManifestByTheCaster,
    /// "Manifest the top card of that player's library" takes the manifesting player's own card
    /// (wrong, CR 701.40a).
    ManifestFromOwnLibrary,
    /// A card an effect chose to manifest or cloak is a plain face-down creature, which its mana cost
    /// does not turn up (wrong, CR 701.40b, 701.58b).
    ChosenManifestIsPlain,
    /// A shuffled face-down pile comes back in the order of its old places (wrong, CR 701.24a, 708.6).
    PileIsNotShuffled,
    /// A card an effect chose to cloak is manifested and has no ward (wrong, CR 701.58a).
    ChosenCloakIsManifest,
    /// A number of cards to manifest is ignored: one card is taken (wrong,
    /// CR 701.40e).
    ManifestCountIgnored,
    /// Only the last creature manifested in a counted manifest loop is collected
    /// into the following set (wrong, CR 608.2c, 701.62a).
    ManifestCollectLastOnly,
    /// Picking one object of a trigger's event group skips members that left the
    /// battlefield before resolution (wrong, CR 608.2h, 707.2).
    EventGroupPickLiveOnly,
    /// Picking one object of a trigger's event group keeps members that left the
    /// battlefield before resolution even when the body moves or changes it (wrong,
    /// CR 608.2b, 608.2d, 400.7).
    EventGroupPickKeptWhenActed,
    /// "That creature", read after a manifest, is the ability's own source, so
    /// the counter lands on it and not on the face-down creature (wrong, CR
    /// 701.62a, 608.2c).
    ManifestedObjectIsTheSource,
    /// "That card", read after a single-card top-of-library exile, is the
    /// ability's own source instead of the exiled card (wrong, CR 406.1,
    /// 608.2c).
    ExiledObjectIsTheSource,
    /// A free cast of the card a top-of-library exile moved drops the free-cast
    /// flag and requires its mana cost (wrong, CR 118.9, 608.2g).
    ExiledPlayCardsNotFree,
    /// The one card a search put in exile is never moved or cast as a set of one:
    /// the instruction that reads it does nothing (wrong, CR 400.7j).
    SearchedOneCardMovesNothing,
    /// The source card an effect exiled and then casts without paying is read as
    /// the old source object, not the card it became (wrong, CR 400.7j).
    SourceBecameCastAsOldSource,
    /// The test of a directly revealed card inverts its filter, so a creature card
    /// fails it (wrong, CR 608.2c, 701.20a).
    DirectRevealInvertsFilter,
    /// "If it's a creature card" of a revealed face-down permanent asks the 2/2 creature it is
    /// while face down, not its card (wrong, CR 701.20a, 708.2a).
    RevealedCardTestReadsPermanent,
    /// "Exile it, then you may cast it" offers the card a source that left in response became
    /// elsewhere (wrong, CR 400.7).
    LeftSourceCastAnyway,
    /// A pick among a target and other cards is asked only while the target is there (wrong,
    /// CR 608.2b).
    PickBesideTargetWaitsForTarget,
    /// A target that is there does not make a pick among it and other cards possible (wrong,
    /// CR 608.2b, 608.2d).
    PickBesideTargetNotCounted,
    /// A pick among a target and other cards is asked with nothing to take (wrong, CR 608.2d).
    PickBesideTargetAsksWithNothing,
    /// A direct reveal shows the source instead of the revealed object (wrong,
    /// CR 701.20a, 608.2c).
    DirectRevealShowsSource,
    /// A card exiled from a hand until its source leaves returns to the battlefield
    /// instead of its owner's hand (wrong, CR 610.3).
    UntilPickedReturnsBattlefield,
    /// "Until an opponent becomes the monarch" is lowered as "until this
    /// leaves the battlefield", so the card returns when the source leaves
    /// instead of when the crown changes (wrong, CR 610.3, 726.1).
    UntilMonarchAsSource,
    /// The exile until an opponent becomes the monarch does not happen when one did earlier in
    /// the turn, before the ability triggered (wrong, CR 610.3b).
    UntilMonarchAnyTime,
    /// The ability's own controller becoming the monarch ends that exile too
    /// (wrong, CR 610.3, 726.1).
    UntilMonarchAnySeat,
    /// A "until the end of your next turn" cast permission on an exiled card
    /// expires at the end of the current turn instead (wrong, CR 611.2a).
    MayPlayUntilThisTurn,
    /// "It", read after the body returned the source, or the object an event
    /// moved, to the battlefield, is the ability's own source, the card as it
    /// was before it left, and not the new object (wrong, CR 400.7, 608.2c).
    ReturnedObjectIsTheOldOne,
    /// A delayed trigger created after a return holds the ability's own source,
    /// not the object the return made, so "sacrifice it at the next end step"
    /// sacrifices the source (wrong, CR 400.7, 603.7c).
    HeldReturnedIsTheSource,
    /// "The chosen creature", read after a pick of a permanent, is the
    /// ability's own source instead of the permanent chosen (wrong, CR
    /// 608.2c, 608.2d).
    PickedObjectIsTheSource,
    /// A step on a permanent that was to be chosen acts on the first player when there was none to
    /// choose (wrong, CR 608.2d, 609.3).
    NothingIsTheFirstPlayer,
    /// A filtered cast from cards exiled by an earlier instruction drops the
    /// card filter and offers any spell among them (wrong, CR 608.2g, 608.2d).
    ExiledCastIgnoresFilter,
    /// Moving the remaining exiled cards to the bottom of the library in a
    /// random order puts them on top instead (wrong, CR 401.4, 608.2c).
    ExiledRestTopOfLibrary,
    /// "That opponent", read after a control change of the target, is the
    /// target's controller now (the caster), not the one it had when the spell
    /// began resolving (wrong, CR 608.2c, 608.2h).
    ControllerReadAfterControlChange,
    /// The as-of pass reads a target the body moves as the op runs, with no
    /// copy taken before the move, so a read after it sees the card the
    /// target became (wrong, CR 608.2h).
    MovedTargetReadAsTheOpRuns,
    /// "You may suspect one of the other creatures" offers creatures that are
    /// already suspected instead of excluding them (wrong, CR 701.60d).
    SuspectPickOffersSuspected,
    /// A loop over the event group that is tested by a filter runs over every
    /// member, ignoring the test (wrong, CR 603.2c, 608.2c).
    EventGroupWhereIgnoresFilter,
    /// "Choose one of them ..." leaves out the instruction that uses the chosen
    /// creature card, so the token never becomes the copy (wrong, CR 608.2c).
    OptionalPickBodyDropped,
    /// "A copy of it" copies the ability's own source instead of the chosen
    /// creature card (wrong, CR 707.2).
    PickedCopyIsSource,
    /// Reducing speed does nothing at all (wrong, CR 608.2c).
    SpeedReduceIgnored,
    /// Reducing speed ignores its floor (wrong, CR 608.2c).
    SpeedFloorIgnored,
}

const MOVED_HOST: &str = "a-real-destroyed-equipment-is-read-as-it-was-last-attached";
const LAST_POWER: &str = "tokens-for-the-power-of-a-sacrificed-creature-count-its-counters";
const LAST_CONTROLLER: &str = "the-last-controller-of-a-sacrificed-creature-makes-the-tokens";
/// A card that enters as a copy as it comes back: its mana value is asked of the card (CR 608.2h).
const BACK: &[&str] = &[
    "a-real-returned-copier-costs-the-mana-value-it-had-in-the-graveyard",
    "a-real-creature-that-returns-a-copier-costs-the-mana-value-it-had-in-the-graveyard",
    "a-real-creature-that-returns-a-copier-gains-the-mana-value-it-had-in-the-graveyard",
    "a-real-spell-with-no-kicker-costs-the-mana-value-of-the-card-it-returned",
    "a-real-kicked-spell-gains-the-mana-value-of-the-card-it-returned",
    "a-real-attacker-that-returns-a-copier-costs-the-mana-value-it-had-in-the-graveyard",
];
const EXILER: &str = "a-real-exile-spell-has-the-creatures-controller-manifest";
const TWO: &str = "a-real-manifest-spell-takes-two-cards-one-at-a-time";
const SURGE: &str = "a-real-manifest-spell-puts-its-counters-on-the-card-it-manifested";
const ROOM: &str = "a-real-rooms-door-trigger-puts-a-counter-on-the-creature-it-manifested";
const EXILE_LAND: &str = "a-real-exile-top-ability-checks-whether-the-exiled-card-is-a-land";
const EXILE_FREE: &str = "a-real-first-spell-exile-trigger-casts-a-nonland-for-free";
const EXILE_NEXT: &str = "a-real-exile-top-trigger-permits-casting-until-end-of-next-turn";
const RETURN_ZOMBIE: &str = "a-real-creature-returned-from-an-opponents-death-becomes-a-zombie";
const RETURN_ATTACH: &str = "a-real-equipment-returns-a-dead-card-and-attaches-to-it";
const RETURN_SWORD: &str =
    "a-real-equipment-in-the-graveyard-returns-and-attaches-to-a-new-creature";

const RETURN_REVEAL_UPKEEP: &str =
    "a-real-revealed-creature-put-onto-the-battlefield-gains-haste-and-is-sacrificed";
const RETURN_REVEAL_ACTIVATED: &str =
    "a-real-revealed-creature-from-an-activation-gains-haste-and-is-sacrificed";

const GIANT: &str = "a-real-chosen-giant-deals-damage-equal-to-its-power";
const COPY: &str = "a-real-chosen-creature-is-the-copy-a-target-becomes";
const LESSER: &str = "a-real-attack-trigger-picks-an-attacker-with-lesser-power";
const AMASS_DAMAGE: &str = "a-real-amass-army-deals-damage-equal-to-its-power-to-each-non-army";
const AMASS_MILL: &str = "a-real-amass-mills-a-player-as-many-cards-as-the-armys-power";
const AMASS_GEAR: &str = "a-real-equipment-attaches-itself-to-the-army-it-amassed";
const SPREE_PICK: &str = "a-real-spree-mode-chooses-a-creature-that-gains-indestructible";
const CONTROL_THEN_DRAW: &str =
    "a-real-control-then-that-opponent-draws-gives-the-draw-to-the-former-controller";
const PILOT_CAST: &str =
    "a-real-pilot-taps-to-exile-six-cast-an-artifact-creature-and-bottom-the-rest";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ManifestByTheCaster, &["701.40a"], &[EXILER]),
    (M::ManifestFromOwnLibrary, &["701.40a"], &["a-real-creature-manifests-the-top-card-of-the-damaged-players-library", "a-real-creature-manifests-in-each-opponents-upkeep-from-that-players-library"]),
    (
        M::PileIsNotShuffled,
        &["701.24a", "708.6"],
        &["a-real-trick-shuffles-its-pile-so-the-seen-creature-arrives-last", "a-real-monk-token-in-the-pile-does-not-come-back", "a-real-shuffled-pile-then-cloak"],
    ),
    (
        M::ChosenManifestIsPlain,
        &["701.40b", "701.58b"],
        &["a-real-altar-manifests-a-card-of-the-hand-that-turns-up-for-its-cost", "a-real-cover-cloaks-two-of-the-five-cards-looked-at", "a-real-muster-manifests-the-creature-cards-of-a-graveyard-unseen"],
    ),
    (
        M::ChosenCloakIsManifest,
        &["701.58b"],
        &["a-real-shaper-cloaks-a-card-of-the-hand-or-grows-the-colorless", "a-real-cover-cloaks-two-of-the-five-cards-looked-at", "a-real-cover-with-one-card-left-in-the-library-cloaks-it", "a-real-trick-cloaks-a-creature-and-the-top-two-cards-tapped"],
    ),
    (
        M::ManifestCountIgnored,
        &["701.40e"],
        &[
            TWO,
            "a-real-manifest-dread-x-times-puts-x-counters-on-each-manifested-creature",
        ],
    ),
    (
        M::ManifestCollectLastOnly,
        &["701.62a"],
        &["a-real-manifest-dread-x-times-puts-x-counters-on-each-manifested-creature"],
    ),
    (
        M::EventGroupPickLiveOnly,
        &["608.2h"],
        &["a-real-graveyard-entry-trigger-copies-a-creature-that-left-before-resolution"],
    ),
    (
        M::EventGroupPickKeptWhenActed,
        &["608.2h"],
        &["a-real-trigger-put-of-a-milled-card-offers-only-one-still-in-the-graveyard"],
    ),
    (M::ManifestedObjectIsTheSource, &["701.62a", "701.40a"], &[ROOM, SURGE]),
    (
        M::ExiledObjectIsTheSource,
        &["406.1"],
        &[EXILE_LAND, EXILE_NEXT],
    ),
    (M::ExiledPlayCardsNotFree, &["608.2g"], &[EXILE_FREE]),
    (
        M::SearchedOneCardMovesNothing,
        &["400.7j"],
        &["a-real-bargained-search-exiles-and-casts"],
    ),
    (
        M::SourceBecameCastAsOldSource,
        &["400.7j"],
        &["a-granted-turn-up-reveals-and-exiles-an-instant"],
    ),
    (
        M::DirectRevealInvertsFilter,
        &["701.20a"],
        &["a-real-reveal-of-face-down-creature-allows-turn-up"],
    ),
    (
        M::RevealedCardTestReadsPermanent,
        &["701.20a"],
        &["a-real-revealed-noncreature-card-stays-face-down"],
    ),
    (
        M::LeftSourceCastAnyway,
        &["400.7"],
        &["a-granted-turn-up-of-a-creature-that-left-does-nothing"],
    ),
    (
        M::PickBesideTargetWaitsForTarget,
        &["608.2b"],
        &["a-real-hand-is-still-revealed-when-the-chosen-creature-left"],
    ),
    (
        M::PickBesideTargetNotCounted,
        &["608.2b"],
        &["a-real-creature-may-be-exiled-when-the-opponent-is-an-illegal-target"],
    ),
    (
        M::PickBesideTargetAsksWithNothing,
        &["608.2d"],
        &["a-real-pick-with-no-nonland-card-and-the-creature-gone-asks-nothing"],
    ),
    (
        M::DirectRevealShowsSource,
        &["701.20a"],
        &["a-real-reveal-of-face-down-creature-allows-turn-up"],
    ),
    (
        M::UntilPickedReturnsBattlefield,
        &["610.3"],
        &["a-real-exiled-hand-card-returns-to-hand-and-creature-to-battlefield"],
    ),
    (
        M::UntilMonarchAsSource,
        &["610.3", "726.1"],
        &["the-exiling-card-leaving-does-not-end-the-monarch-exile"],
    ),
    (
        M::UntilMonarchAnyTime,
        &["610.3"],
        &["an-opponent-who-was-already-the-monarch-does-not-stop-the-exile"],
    ),
    (
        M::UntilMonarchAnySeat,
        &["610.3c", "726.1"],
        &["the-controllers-own-crown-does-not-end-the-exile"],
    ),
    (M::MayPlayUntilThisTurn, &["406.1"], &[EXILE_NEXT]),
    (
        M::ReturnedObjectIsTheOldOne,
        &["400.7"],
        &[
            RETURN_ZOMBIE,
            RETURN_ATTACH,
            RETURN_SWORD,
            RETURN_REVEAL_UPKEEP,
            RETURN_REVEAL_ACTIVATED,
        ],
    ),
    (M::HeldReturnedIsTheSource, &["603.7c"], &[RETURN_REVEAL_UPKEEP, RETURN_REVEAL_ACTIVATED]),
    (
        M::PickedObjectIsTheSource,
        &["608.2h"],
        &[GIANT, COPY, LESSER, AMASS_DAMAGE, AMASS_MILL, AMASS_GEAR, SPREE_PICK],
    ),
    (
        M::NothingIsTheFirstPlayer,
        &["608.2h"],
        &[
            "a-redirect-to-a-chosen-permanent-with-none-to-choose-moves-no-damage",
            "damage-to-the-creature-with-the-least-toughness-with-no-creature-is-dealt-to-no-one",
        ],
    ),
    (M::ExiledCastIgnoresFilter, &["608.2g"], &[PILOT_CAST]),
    (M::ExiledRestTopOfLibrary, &["608.2g"], &[PILOT_CAST]),
    (M::ControllerReadAfterControlChange, &["608.2h"], &[CONTROL_THEN_DRAW]),
    (M::MovedTargetReadAsTheOpRuns, &["608.2h"], &[MOVED_HOST, EXILER, LAST_POWER, LAST_CONTROLLER]),
    (M::MovedTargetReadAsTheOpRuns, &["608.2h"], BACK),
    (
        M::SuspectPickOffersSuspected,
        &["608.2h"],
        &["a-suspected-goat-does-not-offer-an-already-suspected-creature"],
    ),
    (
        M::EventGroupWhereIgnoresFilter,
        &["608.2h"],
        &["a-suspected-goat-does-not-offer-an-already-suspected-creature"],
    ),
    (
        M::OptionalPickBodyDropped,
        &["707.2"],
        &["a-real-planeswalker-copies-one-creature-card-of-the-exile-batch-onto-a-token"],
    ),
    (
        M::PickedCopyIsSource,
        &["707.2"],
        &["a-real-planeswalker-copies-one-creature-card-of-the-exile-batch-onto-a-token"],
    ),
    (
        M::SpeedReduceIgnored,
        &["702.179f"],
        &[
            "a-real-speed-reduces-a-leading-controller-by-one",
            "a-real-speed-two-copies-reduce-twice",
            "a-real-speed-last-known-controller-is-reduced",
        ],
    ),
    (
        M::SpeedFloorIgnored,
        &["702.179f"],
        &["a-real-speed-floor-keeps-one"],
    ),
    (
        M::MovedTargetReadAsTheOpRuns,
        &["608.2h"],
        &["a-real-speed-last-known-controller-is-reduced"],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::ManifestByTheCaster, "gx-compile::routine::keyword_act"),
    (M::ManifestFromOwnLibrary, "gx-compile::routine::keyword_act"),
    (M::ChosenManifestIsPlain, "gx-compile::routine::library"),
    (M::PileIsNotShuffled, "gx-compile::routine::mill_this_way"),
    (M::ChosenCloakIsManifest, "gx-front::lower::keyword_act"),
    (M::ManifestCountIgnored, "gx-compile::routine::keyword_act"),
    (M::ManifestCollectLastOnly, "gx-compile::routine::keyword_act"),
    (M::EventGroupPickLiveOnly, "gx-compile::routine::pick"),
    (M::EventGroupPickKeptWhenActed, "gx-compile::routine::pick"),
    (M::ManifestedObjectIsTheSource, "gx-compile::routine::regs"),
    (M::ExiledObjectIsTheSource, "gx-compile::routine::regs"),
    (M::ExiledPlayCardsNotFree, "gx-compile::routine::play_shown"),
    (M::SearchedOneCardMovesNothing, "gx-compile::routine::mill_this_way"),
    (M::SourceBecameCastAsOldSource, "gx-compile::routine::play_shown"),
    (M::DirectRevealInvertsFilter, "gx-compile::routine::flow"),
    (M::RevealedCardTestReadsPermanent, "gx-compile::routine::flow"),
    (M::LeftSourceCastAnyway, "gx-compile::routine::follow"),
    (M::PickBesideTargetWaitsForTarget, "gx-compile::routine::flow::may"),
    (M::PickBesideTargetNotCounted, "gx-compile::routine::flow::may"),
    (M::PickBesideTargetAsksWithNothing, "gx-compile::routine::flow::may"),
    (M::DirectRevealShowsSource, "gx-compile::routine::drawn_lines"),
    (M::UntilPickedReturnsBattlefield, "gx-compile::routine::until"),
    (M::UntilMonarchAsSource, "gx-compile::routine::until"),
    (M::UntilMonarchAnyTime, "gx-compile::routine::until"),
    (M::UntilMonarchAnySeat, "gx-compile::layout::granted"),
    (M::MayPlayUntilThisTurn, "gx-compile::routine::cast_permit"),
    (M::ReturnedObjectIsTheOldOne, "gx-compile::routine::regs"),
    (M::HeldReturnedIsTheSource, "gx-compile::routine::delayed_trigger"),
    (M::PickedObjectIsTheSource, "gx-compile::routine::regs"),
    (M::NothingIsTheFirstPlayer, "gx-compile::routine::regs"),
    (M::ExiledCastIgnoresFilter, "gx-compile::routine::play_shown"),
    (M::ExiledRestTopOfLibrary, "gx-compile::routine::mill_this_way"),
    (M::ControllerReadAfterControlChange, "gx-compile::routine::value"),
    (M::MovedTargetReadAsTheOpRuns, "gx-compile::routine::asof"),
    (M::SuspectPickOffersSuspected, "gx-compile::routine::each_obj"),
    (M::EventGroupWhereIgnoresFilter, "gx-compile::routine::each_obj"),
    (M::OptionalPickBodyDropped, "gx-compile::routine::flow"),
    (M::PickedCopyIsSource, "gx-compile::layout::copy"),
    (M::SpeedReduceIgnored, "gx-compile::routine::seats"),
    (M::SpeedFloorIgnored, "gx-compile::routine::seats"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ManifestByTheCaster => "manifest-by-the-caster",
        M::ManifestFromOwnLibrary => "manifest-from-own-library",
        M::ChosenManifestIsPlain => "chosen-manifest-is-plain",
        M::PileIsNotShuffled => "pile-is-not-shuffled",
        M::ChosenCloakIsManifest => "cloaked-cards-are-manifested",
        M::ManifestCountIgnored => "manifest-count-ignored",
        M::ManifestCollectLastOnly => "manifest-collect-last-only",
        M::EventGroupPickLiveOnly => "event-group-pick-live-only",
        M::EventGroupPickKeptWhenActed => "event-group-pick-kept-when-acted",
        M::ManifestedObjectIsTheSource => "manifested-object-is-the-source",
        M::ExiledObjectIsTheSource => "exiled-object-is-the-source",
        M::ExiledPlayCardsNotFree => "exiled-play-cards-not-free",
        M::SearchedOneCardMovesNothing => "searched-one-card-moves-nothing",
        M::SourceBecameCastAsOldSource => "source-became-cast-as-old-source",
        M::DirectRevealInvertsFilter => "direct-reveal-inverts-filter",
        M::RevealedCardTestReadsPermanent => "revealed-card-test-reads-permanent",
        M::LeftSourceCastAnyway => "left-source-cast-anyway",
        M::PickBesideTargetWaitsForTarget => "pick-beside-target-waits-for-target",
        M::PickBesideTargetNotCounted => "pick-beside-target-not-counted",
        M::PickBesideTargetAsksWithNothing => "pick-beside-target-asks-with-nothing",
        M::DirectRevealShowsSource => "direct-reveal-shows-source",
        M::UntilPickedReturnsBattlefield => "until-picked-returns-battlefield",
        M::UntilMonarchAsSource => "until-monarch-as-source",
        M::UntilMonarchAnyTime => "until-monarch-any-time",
        M::UntilMonarchAnySeat => "until-monarch-any-seat",
        M::MayPlayUntilThisTurn => "may-play-until-this-turn",
        M::ReturnedObjectIsTheOldOne => "returned-object-is-the-old-one",
        M::HeldReturnedIsTheSource => "held-returned-is-the-source",
        M::PickedObjectIsTheSource => "picked-object-is-the-source",
        M::NothingIsTheFirstPlayer => "nothing-is-the-first-player",
        M::ExiledCastIgnoresFilter => "exiled-cast-ignores-filter",
        M::ExiledRestTopOfLibrary => "exiled-rest-top-of-library",
        M::ControllerReadAfterControlChange => "controller-read-after-control-change",
        M::MovedTargetReadAsTheOpRuns => "asof-moved-target-read-now",
        M::SuspectPickOffersSuspected => "suspect-pick-offers-suspected",
        M::EventGroupWhereIgnoresFilter => "event-group-where-ignores-filter",
        M::OptionalPickBodyDropped => "optional-pick-body-dropped",
        M::PickedCopyIsSource => "picked-copy-is-source",
        M::SpeedReduceIgnored => "speed-reduce-ignored",
        M::SpeedFloorIgnored => "speed-floor-ignored",
    }
}
