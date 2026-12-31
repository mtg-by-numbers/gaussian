// group: EngStaticSeats + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_static_seats`: wrong engines for a static that asks for a
//! dungeon its controller completed (CR 309.7), for more cards in hand than each opponent
//! (402.3), for the counters on a group of permanents (122.1), for what an opponent did or was dealt
//! this turn (102.2, 800.4i), and for the most common colour (105.1). Each variant turns on a cold
//! `gx_state::mutant::on` point in `gx-view`. Debug builds only.

group! {
    EngStaticSeats;
    /// A dungeon that any player completed counts.
    DungeonOfAnyPlayer,
    /// As many cards as an opponent holds are enough.
    HandTieIsMost,
    /// One opponent with fewer cards is enough.
    MoreThanOneOpponent,
    /// Each permanent with a counter counts once, whatever it holds.
    CountersCountPermanents,
    /// The counters of the one permanent with the most count, not all of them together.
    CountersOfOnePermanent,
    /// Every counter counts, not every kind of them.
    CounterKindsCountCounters,
    /// What happened to an opponent this turn is asked of the static's controller.
    OpponentIsController,
    /// An opponent who left the game was dealt no damage this turn.
    LeaverForgotten,
    /// Only the permanents of the static's controller say which colour is most common.
    ColourOfController,
    /// A colour that two of the permanents have is one that all share.
    ColourOfTwo,
    /// The aura is asked for the most common colour and not its host.
    ColourOfTheAura,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DungeonOfAnyPlayer, "static-dungeon-of-any-player"),
    (M::HandTieIsMost, "most-in-hand-with-a-tie"),
    (M::MoreThanOneOpponent, "most-in-hand-of-two"),
    (
        M::CountersCountPermanents,
        "static-counters-count-permanents",
    ),
    (
        M::CountersOfOnePermanent,
        "static-counters-of-one-permanent",
    ),
    (
        M::CounterKindsCountCounters,
        "static-counter-kinds-count-counters",
    ),
    (
        M::OpponentIsController,
        "static-opponent-history-reads-controller",
    ),
    (M::LeaverForgotten, "static-history-forgets-who-left"),
    (
        M::ColourOfController,
        "static-common-colour-of-its-controller",
    ),
    (M::ColourOfTwo, "static-colour-that-two-share"),
    (M::ColourOfTheAura, "static-common-colour-of-the-aura"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const DUNGEON: &str = "a-real-static-asks-whether-its-controller-completed-a-dungeon";
const HANDS: &str = "a-real-static-asks-for-more-cards-in-hand-than-each-opponent";
const EMPTY: &str = "a-real-static-asks-nothing-of-equal-hands-of-no-cards";
const KINDS: &str = "a-real-defender-attacks-while-creatures-hold-two-counters-of-any-kind";
const FLIES: &str = "a-real-creature-flies-while-an-opponent-was-dealt-noncombat-damage-this-turn";
const COLOURS: &str = "five-real-creatures-are-smaller-while-their-colour-is-most-common";
const ALIKE: &str = "real-creatures-are-larger-while-they-all-share-one-colour";
const HOST: &str = "a-real-aura-makes-its-host-larger-unless-its-colour-is-most-common";
const LEFT: &str = "a-real-creature-attacks-though-the-opponent-who-was-dealt-damage-left";
const EACH: &str = "two-real-creatures-with-a-counter-each-let-a-defender-attack";

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::DungeonOfAnyPlayer, &["309.7"], &[DUNGEON]),
    (M::HandTieIsMost, &["611.3a"], &[HANDS, EMPTY]),
    (M::MoreThanOneOpponent, &["611.3a"], &[HANDS]),
    (M::CountersCountPermanents, &["611.3a"], &[KINDS]),
    (M::CountersOfOnePermanent, &["611.3a"], &[EACH]),
    (
        M::CounterKindsCountCounters,
        &["611.3a"],
        &["a-real-static-counts-kinds-of-counters-among-creatures"],
    ),
    (M::OpponentIsController, &["611.3a"], &[FLIES, LEFT]),
    (M::LeaverForgotten, &["800.4i"], &[FLIES, LEFT]),
    (M::ColourOfController, &["611.3a"], &[COLOURS]),
    (M::ColourOfTwo, &["611.3a"], &[ALIKE]),
    (M::ColourOfTheAura, &["611.3a"], &[HOST]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DungeonOfAnyPlayer, "gx-view::chars::scope::board"),
    (M::HandTieIsMost, "gx-view::chars::scope::board"),
    (M::MoreThanOneOpponent, "gx-view::chars::scope::board"),
    (M::CountersCountPermanents, "gx-view::chars::scope::board"),
    (M::CountersOfOnePermanent, "gx-view::chars::scope::board"),
    (
        M::CounterKindsCountCounters,
        "gx-view::chars::scope::board",
    ),
    (M::OpponentIsController, "gx-view::chars::scope::board"),
    (M::LeaverForgotten, "gx-view::chars::scope::board"),
    (M::ColourOfController, "gx-view::chars::scope::board"),
    (M::ColourOfTwo, "gx-view::chars::scope::board"),
    (M::ColourOfTheAura, "gx-view::chars::scope::board"),
];
