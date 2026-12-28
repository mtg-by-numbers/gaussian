// group: EngTargetChooser + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_target_chooser`: the engine points for who chooses
//! a target (CR 603.3d, 601.2c) and for targets that must have something in common: an owner or a
//! type (CR 601.2c, 608.2b, 115.7d). A variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngTargetChooser;
    /// The controller of the ability chooses its targets, whoever the text names (CR 603.3d).
    TargetChooserIsController,
    /// A card that left its graveyard was nobody's, so no other target shares its owner
    /// (CR 108.4a, 601.2c, 608.2b).
    GoneTargetSharesNoPlayer,
    /// A new first target is offered from a graveyard with no card for a later place (CR 115.7d).
    NewFirstStrandsLater,
    /// A later place may keep its card though the new first target is of another graveyard
    /// (CR 115.7d).
    KeptOfAnotherGraveyard,
    /// The controller may name an opponent who has no target to choose (CR 601.2c).
    NamesOpponentWithNoTarget,
    /// One opponent, once named, chooses every target that is an opponent's choice (CR 601.2c).
    OpponentNamedOnce,
    /// Of two targets that share no type any more the first stays legal (CR 608.2b).
    UnlikeFirstStaysLegal,
    /// A new first target is offered though nothing of its type goes with it (CR 115.7d).
    NewFirstGoesWithNone,
    /// The later target may stay though it is unlike the new first one (CR 115.7d).
    KeptUnlikeNewFirst,
    /// The owner of a first target that left stands for its controller, against the later target
    /// "of a different player" (CR 608.2b).
    GoneTargetKeepsItsOwner,
    /// The first legal target is taken where one is chosen at random (CR 603.3d).
    RandomTargetTakesFirst,
}

const ANY_TWO: &str = "two-targets-of-one-spell-are-chosen-by-two-opponents";
const NAMED: &str = "an-ability-names-an-opponent-who-has-a-creature-to-choose";
const UNLIKE: &str = "a-real-chapter-whose-two-targets-share-no-type-any-more-asks-nothing";
const ONE_PLAYER: &str =
    "two-targets-of-different-players-that-one-player-now-controls-are-both-illegal";
const COPY_PLAYERS: &str = "a-copys-second-target-changes-with-a-first-of-the-same-player";
const OWNER: &str = "a-target-stays-legal-when-its-player-owned-the-other-that-left";
const COPY_PAIR: &str = "a-copys-second-target-changes-with-a-first-of-another-type";
const COPY: &str = "a-real-copys-new-first-graveyard-card-needs-one-for-every-later-place";
const CHANGED: &str = "a-real-spells-new-targets-all-come-from-the-new-first-ones-graveyard";

const RANDOM: [&str; 2] = [
    "a-real-entry-fights-a-creature-named-at-random",
    "a-real-ability-deals-damage-to-any-target-named-at-random",
];

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::TargetChooserIsController,
        "target-chooser-is-controller",
    ),
    (M::GoneTargetSharesNoPlayer, "gone-target-shares-no-player"),
    (M::NewFirstStrandsLater, "new-first-target-strands-later"),
    (
        M::KeptOfAnotherGraveyard,
        "kept-target-of-another-graveyard",
    ),
    (
        M::NamesOpponentWithNoTarget,
        "names-an-opponent-with-no-target",
    ),
    (M::OpponentNamedOnce, "opponent-named-once"),
    (M::UnlikeFirstStaysLegal, "unlike-first-target-stays-legal"),
    (M::NewFirstGoesWithNone, "new-first-target-goes-with-none"),
    (M::KeptUnlikeNewFirst, "kept-target-unlike-new-first"),
    (M::GoneTargetKeepsItsOwner, "gone-target-keeps-its-owner"),
    (M::RandomTargetTakesFirst, "random-target-takes-first"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TargetChooserIsController,
        &["603.3d"],
        &["a-real-upkeep-trigger-lets-that-player-choose-the-target-and-judges-it-for-its-controller"],
    ),
    (
        M::GoneTargetSharesNoPlayer,
        &["601.2c"],
        &["three-real-targets-from-one-graveyard-are-chosen-only-where-three-stand"],
    ),
    (M::NewFirstStrandsLater, &["115.7d"], &[COPY, CHANGED]),
    (M::KeptOfAnotherGraveyard, &["115.7d"], &[COPY, CHANGED]),
    (M::NamesOpponentWithNoTarget, &["601.2c"], &[NAMED]),
    (M::OpponentNamedOnce, &["601.2c"], &[ANY_TWO]),
    (M::UnlikeFirstStaysLegal, &["608.2b", "601.2c"], &[UNLIKE, ONE_PLAYER]),
    (M::NewFirstGoesWithNone, &["707.10c"], &[COPY_PAIR]),
    (M::KeptUnlikeNewFirst, &["707.10c"], &[COPY_PAIR, COPY_PLAYERS]),
    (M::GoneTargetKeepsItsOwner, &["601.2c"], &[OWNER]),
    (M::RandomTargetTakesFirst, &["115.5", "603.3d"], &RANDOM),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::TargetChooserIsController,
        "gx-core::control::trigger::targets",
    ),
    (
        M::GoneTargetSharesNoPlayer,
        "gx-core::filter_cx::targets",
    ),
    (M::NewFirstStrandsLater, "gx-core::control::cast::shared"),
    (M::KeptOfAnotherGraveyard, "gx-core::control::cast::shared"),
    (
        M::NamesOpponentWithNoTarget,
        "gx-core::control::cast::chooser",
    ),
    (M::OpponentNamedOnce, "gx-core::control::cast::chooser"),
    (M::UnlikeFirstStaysLegal, "gx-core::control::cast::shared"),
    (M::NewFirstGoesWithNone, "gx-core::control::cast::shared"),
    (M::KeptUnlikeNewFirst, "gx-core::control::cast::shared"),
    (M::GoneTargetKeepsItsOwner, "gx-core::filter_cx::targets"),
    (
        M::RandomTargetTakesFirst,
        "gx-core::control::trigger::chooser",
    ),
];
