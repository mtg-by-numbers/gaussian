// group: EngAttraction + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_attraction`: engine points for Attractions (CR 701.51, 701.52, 702.159,
//! 703.4g, 718), each a one-line wrong branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md,
//! "Engine points").

group! {
    EngAttraction;
    /// Opening an Attraction takes the bottom card of the Attraction deck (CR 701.51b).
    OpensTheBottomAttraction,
    /// An Attraction that is destroyed or returned to the hand goes there, not to the junkyard (CR 718.6).
    AttractionGoesToTheGraveyard,
    /// An Attraction card cast from exile is put on the stack, as any other card (CR 718.6).
    AttractionIsPutOnTheStack,
    /// A token that is a copy of an Attraction goes to the junkyard, as if it had the back of the card (CR 718.6).
    TokenHasTheAttractionBack,
    /// A card with the usual back goes to the junkyard too (CR 718.1, 718.6).
    EveryCardHasTheAttractionBack,
    /// The Attractions of a deck are shuffled into the library as the game starts (CR 718.2).
    AttractionsStayInTheLibrary,
    /// Nobody rolls to visit as their precombat main phase begins (CR 703.4g).
    NoRollToVisitEachTurn,
    /// A player who controls no Attraction rolls to visit too (CR 703.4g).
    RollsToVisitWithoutAttractions,
    /// A roll to visit visits the Attractions of every player (CR 701.52a).
    VisitsEveryPlayers,
    /// An Attraction is visited whatever the result (CR 702.159a).
    VisitsAnUnlitNumber,
    /// A copy of an Attraction has the lights of its own card, which has none (CR 707.2).
    CopiedAttractionOwnLights,
    /// What a roll visits is the number on the die, whatever an effect makes of it (CR 701.52a).
    VisitReadsTheRollAsDrawn,
    /// A roll to visit whose result an effect makes 0 is no roll (CR 706.2).
    AResultOfZeroIsNoRoll,
    /// An Attraction visited twice in a turn is two of the "Attractions you have visited this turn" (CR 701.52a).
    VisitedTwiceCountsTwice,
    /// An Attraction that was put elsewhere was opened too (CR 701.51c).
    OpenedThoughItNeverEntered,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OpensTheBottomAttraction, "opens-the-bottom-attraction"),
    (
        M::AttractionGoesToTheGraveyard,
        "attraction-goes-to-the-graveyard",
    ),
    (
        M::AttractionIsPutOnTheStack,
        "attraction-is-put-on-the-stack",
    ),
    (
        M::TokenHasTheAttractionBack,
        "token-has-the-attraction-back",
    ),
    (
        M::EveryCardHasTheAttractionBack,
        "every-card-has-the-attraction-back",
    ),
    (
        M::AttractionsStayInTheLibrary,
        "attractions-stay-in-the-library",
    ),
    (M::NoRollToVisitEachTurn, "no-roll-to-visit-each-turn"),
    (
        M::RollsToVisitWithoutAttractions,
        "rolls-to-visit-without-attractions",
    ),
    (M::VisitsEveryPlayers, "visits-every-players"),
    (M::VisitsAnUnlitNumber, "visits-an-unlit-number"),
    (M::CopiedAttractionOwnLights, "copied-attraction-own-lights"),
    (M::VisitReadsTheRollAsDrawn, "visit-reads-the-roll-as-drawn"),
    (M::AResultOfZeroIsNoRoll, "a-result-of-zero-is-no-roll"),
    (M::VisitedTwiceCountsTwice, "visited-twice-counts-twice"),
    (
        M::OpenedThoughItNeverEntered,
        "opened-though-it-never-entered",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OpensTheBottomAttraction,
        &["701.51b", "718.3"],
        &[
            "a-real-creature-opens-the-top-attraction-of-its-controllers-deck",
            "a-real-spell-opens-two-attractions-one-after-the-other",
        ],
    ),
    (
        M::AttractionGoesToTheGraveyard,
        &["718.6", "718.6a"],
        &[
            "a-real-destroyed-attraction-goes-to-its-owners-junkyard",
            "a-real-attraction-returned-to-the-hand-goes-to-the-junkyard",
        ],
    ),
    (
        M::AttractionIsPutOnTheStack,
        &["718.6"],
        &[
            "a-real-attraction-cast-from-exile-goes-to-the-junkyard",
            "a-real-attraction-cast-on-a-later-turn-goes-to-its-owners-junkyard",
        ],
    ),
    (
        M::AResultOfZeroIsNoRoll,
        &["701.52a"],
        &["a-real-roll-to-visit-of-zero-is-a-roll"],
    ),
    (
        M::TokenHasTheAttractionBack,
        &["718.6"],
        &["a-real-token-copy-of-an-attraction-does-not-go-to-the-junkyard"],
    ),
    (
        M::EveryCardHasTheAttractionBack,
        &["718.6", "718.1"],
        &["a-real-artifact-that-copies-an-attraction-goes-to-the-graveyard"],
    ),
    (
        M::AttractionsStayInTheLibrary,
        &["718.2"],
        &["a-real-attraction-deck-is-apart-from-the-library"],
    ),
    (
        M::NoRollToVisitEachTurn,
        &["703.4g", "505.5", "718.4"],
        &["a-real-attraction-is-visited-as-the-main-phase-begins"],
    ),
    (
        M::RollsToVisitWithoutAttractions,
        &["703.4g"],
        &["a-real-attraction-of-another-player-has-nobody-roll"],
    ),
    (
        M::VisitsEveryPlayers,
        &["701.52a"],
        &[
            "a-real-attraction-is-visited-as-the-main-phase-begins",
            "a-real-creature-has-its-controller-roll-to-visit",
        ],
    ),
    (
        M::VisitsAnUnlitNumber,
        &["702.159a"],
        &[
            "a-real-attraction-is-visited-as-the-main-phase-begins",
            "a-real-number-that-is-not-lit-up-visits-nothing",
        ],
    ),
    (
        M::CopiedAttractionOwnLights,
        &["707.2", "702.159a"],
        &["a-real-copy-of-an-attraction-has-its-lights"],
    ),
    (
        M::VisitReadsTheRollAsDrawn,
        &["701.52a", "703.4g"],
        &["a-real-roll-to-visit-has-its-result-changed"],
    ),
    (
        M::VisitedTwiceCountsTwice,
        &["701.52a"],
        &["a-real-attraction-visited-twice-is-one-visited"],
    ),
    (
        M::OpenedThoughItNeverEntered,
        &["701.51c"],
        &["a-real-attraction-kept-off-the-battlefield-was-not-opened"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OpensTheBottomAttraction, "gx-core::exec::attraction"),
    (
        M::AttractionGoesToTheGraveyard,
        "gx-view::repl_index::junkyard",
    ),
    (
        M::AttractionIsPutOnTheStack,
        "gx-core::control::cast::begin",
    ),
    (
        M::AResultOfZeroIsNoRoll,
        "gx-core::control::step::attraction",
    ),
    (M::TokenHasTheAttractionBack, "gx-view::attraction"),
    (M::EveryCardHasTheAttractionBack, "gx-view::attraction"),
    (
        M::AttractionsStayInTheLibrary,
        "gx-core::control::game::setup",
    ),
    (
        M::NoRollToVisitEachTurn,
        "gx-core::control::step::attraction",
    ),
    (
        M::RollsToVisitWithoutAttractions,
        "gx-core::control::step::attraction",
    ),
    (M::VisitsEveryPlayers, "gx-core::exec::attraction"),
    (M::VisitsAnUnlitNumber, "gx-core::exec::attraction"),
    (M::CopiedAttractionOwnLights, "gx-view::attraction"),
    (
        M::VisitReadsTheRollAsDrawn,
        "gx-core::control::step::attraction",
    ),
    (M::VisitedTwiceCountsTwice, "gx-core::exec::attraction"),
    (M::OpenedThoughItNeverEntered, "gx-core::exec::attraction"),
];
