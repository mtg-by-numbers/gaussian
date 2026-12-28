//! `gx-ir::library`: the typed IR: searching and shuffling a library, scrying and surveilling, putting found cards into play (CR 701.23, 701.24, 701.22, 701.25, 400.6).
//!
//! A [`Library`] is one instruction of the family. A [`Library::Search`]
//! leaves the cards its searcher found in result register `into` (the
//! grammar's instruction result); a later [`Library::Put`] moves
//! [`Chosen::Selected`] of that register, or any object set the engine
//! already lowers, to a zone. A search finds up to `max` cards, or exactly
//! `max` when `exact` and the search names no quality (CR 701.23b: a search
//! for a card with a stated quality may find fewer, or none).
//!
//! `Scry` and `Surveil` are in the IR for the day the engine folds the
//! library order they write; nothing lowers to them yet.
//!
//! [`Library::LookTake`] looks at the top cards and takes some of them,
//! [`Library::RevealUntil`] reveals from the top until a card passes a
//! filter; both put the rest on the bottom in a random order (CR 401.4).
//! [`Library::RevealFound`] reveals what a search found (CR 701.20a).
//! [`Library::SplitFound`] splits what a search found between two places.
//! [`Library::ExileTop`] exiles the top cards of a library face up (CR 401.1,
//! 406.1, 406.2, 608.2c). [`Library::ExileHeld`] exiles them from any
//! player's library for the controller to play, with a window of
//! [`HeldUntil`] (CR 611.2a, 400.7, 609.4b, 406.3).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::{Counter, Destination};
use crate::filter::{Filter, ObjSet, PlayerRef, PlayerSet};
use crate::flow::Cond;
use crate::value::Value;

/// The objects a [`Library::Put`] moves.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Chosen {
    /// The cards a [`Library::Search`] with this `into` found.
    Selected(u8),
    /// Any object set the engine already lowers.
    Set(ObjSet),
}

/// Which other face a permanent enters with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Turned {
    /// Transformed: back face up (CR 712.11a, 714.4).
    Transformed,
    /// Flipped: the lower half of a flip card (CR 710.2).
    Flipped,
    /// Face down, with the characteristics the effect lists (CR 708.2, 708.3).
    FaceDown(FaceDown),
}

/// What a card that an effect puts onto the battlefield face down is there (CR 708.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FaceDown {
    /// A 2/2 creature: the effect lists nothing.
    Plain,
    /// "It's a 2/2 Cyberman artifact creature."
    Cyberman,
    /// "It's a 5/5 artifact creature."
    Artifact5,
    /// "It's a Forest land."
    Forest,
}

/// Where a [`Library::Put`] puts its objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dest {
    /// Onto the battlefield (CR 400.6, 110.2a).
    Battlefield,
    /// To a zone, as a plain move.
    Zone(Destination),
    /// Onto the battlefield under each object's own owner's control (CR 110.2a, 400.6).
    BattlefieldUnderOwner,
    /// Onto the battlefield with its other face: transformed or flipped.
    BattlefieldTurned(Turned),
    /// Onto the battlefield tapped and attacking the player the event names
    /// (CR 508.4, 508.3a, 506.3): a look-take's put, nothing else.
    BattlefieldAttacking,
}

/// When a [`Library::ExileUntil`] stops.
#[derive(Clone, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum ExileStop {
    /// Once a card passes the filter, tested as it is taken from the library.
    Found(Filter),
    /// Once the exiled cards' mana values add up to at least this (CR 202.3).
    ManaValue(u16),
}

/// How long a card exiled by [`Library::ExilePlayable`] may be played (CR 601.2,
/// 305.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlayUntil {
    /// Until the end of this turn.
    ThisTurn,
    /// Until the end of its controller's next turn.
    EndOfYourNextTurn,
    /// Until the end step of its controller's next turn.
    YourNextEndStep,
}

/// How long the permission of a [`Library::ExileHeld`] lasts (CR 611.2a, 400.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HeldUntil {
    /// Until the end of this turn.
    ThisTurn,
    /// Until the end of its controller's next turn.
    EndOfYourNextTurn,
    /// Until the end step of its controller's next turn.
    YourNextEndStep,
    /// For as long as the card stays in exile: the permission ends only when
    /// the card leaves it (CR 400.7), whatever the source does (CR 611.2a).
    WhileExiled,
}

/// How many cards [`Library::LookArrange`] takes (CR 701.20).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Take {
    /// Up to this many.
    UpTo(u8),
    /// Any number.
    Any,
    // M1P-2b
    /// Exactly this many of the cards that pass the pick, or every one of
    /// them when fewer pass (a mandatory take, CR 701.20a).
    Exactly(u8),
}

/// Where the cards not taken go (CR 401.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rest {
    /// The bottom of the library, in a random order (CR 401.4).
    Bottom,
    /// The top of the library, in any order (CR 401.4).
    Top,
    /// The graveyard.
    Graveyard,
    // M1P-3b
    /// Exile: each card is exiled as it is taken from the top, and stays
    /// there.
    Exile,
    // SIGN: #4370 PR 2, appended
    /// The bottom of the library, in an order the player chooses and shows to
    /// nobody (CR 401.4).
    BottomChosen,
    // SIGN: #3495, appended
    /// The cards not taken stay in the library where they are, and nothing
    /// is put back: a later instruction shuffles (CR 401.4, 701.24a).
    Stay,
    // SIGN: #7296, appended
    /// Their owner's hand.
    Hand,
    // SIGN: #7296 PR 9, appended
    /// The graveyard, if the player who looks says so; else they stay where they are
    /// (CR 608.2d).
    MayGraveyard,
    /// The bottom of the library, if the player who looks says so; else they stay where they
    /// are (CR 608.2d, 401.4).
    MayBottom,
    // appended
    /// One of them, the player's choice, goes to the bottom of the library, then the others to
    /// exile, in the order of the text (CR 608.2c): with one card not taken, none is exiled.
    BottomThenExile,
}

// SIGN: #4369 PR 3, appended
/// What a [`Library::SearchPair`] finds (CR 701.23a, 701.23b).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Pair {
    /// Up to one card of each filter, two to five of them; a card that passes
    /// several stands for any one (CR 701.23b, 608.2c).
    OfEach(Vec<Filter>),
    // SIGN: #4369 PR 3b, appended
    /// Up to `max` (two) basic land cards that share a land type: the first
    /// card is free, a later one is offered only if it has a basic land type
    /// every card found has; a card with none is found alone (CR 205.3i,
    /// 305.6, 701.23b).
    SharedLandType {
        /// The cards that may be found: basic land cards.
        filter: Filter,
        /// The most cards found.
        max: u8,
    },
}

// SIGN: #3499, appended
/// What happens to the objects of one pile once a pile is chosen (CR 700.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PileFate {
    /// Each object is destroyed (CR 701.8a).
    Destroy,
    /// Each object is exiled, face up (CR 406.1).
    Exile,
    /// Each object is put onto the battlefield under the controller's control (CR 400.6, 110.2a).
    Battlefield,
}

// SIGN: #3499, appended
/// "Separate `set` into two piles. `chooser` chooses one": the controller separates every
/// object of `set` (a set in any zone, worked out as the instruction begins) into two piles,
/// either of which may be empty (CR 700.3, 700.3d); `chooser` chooses one; `chosen` happens
/// to each object of the chosen pile and `other` to each of the other. Every object is in
/// exactly one pile (700.3a), a pile is not an object (700.3b), and nothing moves while the
/// piles are made (700.3c).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SeparateSet {
    /// The objects separated.
    pub set: ObjSet,
    /// Who chooses a pile; `None` is one of the controller's opponents, picked by the controller.
    pub chooser: Option<PlayerRef>,
    /// What happens to each object of the chosen pile.
    pub chosen: Option<PileFate>,
    /// What happens to each object of the other pile.
    pub other: Option<PileFate>,
}

// SIGN: #7300, appended
/// `searcher` searches `owner`'s zones, all named ones together, for up to `max` cards passing
/// the filter, or for up to one card of each of several filters (CR 701.23a, 701.23b). The found
/// cards go to result register `into`, as for [`Library::Search`].
///
/// With `asked` the text says "and/or": the searcher says first whether they search the library,
/// and the other zones are searched when they do not. A no looks at nothing in the library and
/// offers nothing of it. `Cond::LibrarySearched` reads the answer (CR 701.24a, 608.2c).
///
/// A card in the library or the hand may be left there (CR 701.23b); a match in a graveyard is
/// public (CR 400.2) and is found: the search ends without a find only if a hidden zone could
/// have been searched alone, or no graveyard card passes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SearchZones {
    /// Who searches and chooses.
    pub searcher: PlayerRef,
    /// Whose zones.
    pub owner: PlayerRef,
    /// The searcher chooses whether the library is searched; else it is.
    pub asked: bool,
    /// The graveyard is searched too.
    pub graveyard: bool,
    /// The hand is searched too.
    pub hand: bool,
    /// What a found card must be: one filter for up to `max` cards, or two to five filters for
    /// up to one card of each.
    pub filters: Vec<Filter>,
    /// The most cards found with one filter; 255 is any number.
    pub max: u8,
    /// "All cards": every match in the graveyard is found, whatever else is (CR 701.23b, 400.2).
    pub every: bool,
    /// The result register the found cards are kept in.
    pub into: u8,
}

/// One library instruction (CR 701.23, 701.24, 701.22, 701.25).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Library {
    /// `searcher` searches `owner`'s library for up to `max` cards passing
    /// `filter` (exactly `max` when `exact` and `filter` is `Any`); the
    /// found cards go to result register `into` (CR 701.23a).
    Search {
        /// Who searches and chooses.
        searcher: PlayerRef,
        /// Whose library.
        owner: PlayerRef,
        /// What a found card must be.
        filter: Filter,
        /// The most cards found.
        max: u8,
        /// The search must find `max` cards when it can.
        exact: bool,
        /// The result register the found cards are kept in.
        into: u8,
    },
    /// Shuffle each player's library (CR 701.24a).
    Shuffle(PlayerSet),
    /// Look at the top `n` cards and arrange them (CR 701.22a); not lowered.
    Scry(PlayerRef, Value),
    /// Look at the top `n` cards, some to the graveyard, the rest arranged
    /// (CR 701.25a); not lowered.
    Surveil(PlayerRef, Value),
    /// Put the chosen objects somewhere (CR 400.6): onto the battlefield
    /// `tapped` (CR 614.1d) under `controller`'s control (CR 110.2a), or to
    /// a zone.
    Put {
        /// What moves.
        from: Chosen,
        /// Where it goes.
        to: Dest,
        /// It enters tapped (only onto the battlefield).
        tapped: bool,
        /// Who controls it as it enters (only onto the battlefield).
        controller: PlayerRef,
    },
    /// `player` looks at the top `n` cards of their library (CR 701.20e),
    /// takes up to `upto` of them passing `pick`, each revealed when `reveal`
    /// (CR 701.20a), to `to` (`tapped` onto the battlefield); the rest go to
    /// the bottom in a random order (CR 401.4).
    LookTake {
        /// Who looks, and whose library.
        player: PlayerRef,
        /// How many cards from the top.
        n: Value,
        /// What a taken card must be.
        pick: Filter,
        /// The most cards taken.
        upto: u8,
        /// A taken card is revealed first.
        reveal: bool,
        /// Where a taken card goes.
        to: Dest,
        /// It enters tapped (only onto the battlefield).
        tapped: bool,
    },
    /// `player` reveals cards from the top of their library until one passes
    /// `filter` (CR 701.20a); it goes to `to` (`tapped` onto the
    /// battlefield); the rest, and it too when no card passes, go to the
    /// bottom in a random order (CR 401.4).
    RevealUntil {
        /// Who reveals, and whose library.
        player: PlayerRef,
        /// What the card searched for is.
        filter: Filter,
        /// Where it goes.
        to: Dest,
        /// It enters tapped (only onto the battlefield).
        tapped: bool,
    },
    /// Reveal the cards the [`Library::Search`] with this `into` found
    /// (CR 701.20a).
    RevealFound(u8),
    /// Look at the top `n`, exile one face down linked to the source under
    /// `link`, the rest on the bottom in a random order (CR 702.75a, 607.2a,
    /// 401.4).
    Hideaway {
        /// How many cards from the top.
        n: u8,
        /// Which link the exiled card is under.
        link: u8,
    },
    // M1P-0b (seam M1P)
    /// `player` exiles the top `n` cards of their library (all of them, or
    /// when `choose_one` one of them they choose); they may play the exiled
    /// cards until `until` (CR 601.2, 305.1).
    ExilePlayable {
        /// Whose library, and who may play.
        player: PlayerRef,
        /// How many cards from the top.
        n: Value,
        /// Only one of the exiled cards may be played.
        choose_one: bool,
        /// How long they may be played.
        until: PlayUntil,
    },
    /// `player` looks at the top `n` cards and takes `take` of them passing
    /// `pick` to `to`, each revealed when `reveal` (CR 701.20); `rest` go
    /// where it says (CR 401.4).
    LookArrange {
        /// Who looks, and whose library.
        player: PlayerRef,
        /// How many cards from the top.
        n: Value,
        /// What a taken card must be.
        pick: Filter,
        /// How many are taken.
        take: Take,
        /// A taken card is revealed first.
        reveal: bool,
        /// Where a taken card goes.
        to: Dest,
        /// It enters tapped (only onto the battlefield).
        tapped: bool,
        /// Where the others go.
        rest: Rest,
    },
    /// `player` reveals cards from the top until one passes `filter`
    /// (CR 701.20a); it goes to `to`, or is cast free when `cast_free` holds
    /// a mana value limit (CR 701.57a); the rest go to `rest`; the found
    /// card is kept in result register `into`.
    RevealUntilRest {
        /// Who reveals, and whose library.
        player: PlayerRef,
        /// What the card searched for is.
        filter: Filter,
        /// Where it goes.
        to: Dest,
        /// Where the others go.
        rest: Rest,
        /// The card may be cast without paying its mana cost when its mana
        /// value is at most this.
        cast_free: Option<Value>,
        /// The result register the found card is kept in.
        into: u8,
    },
    /// `player` exiles cards from the top of their library one at a time until `stop` holds or
    /// none is left; the instructions after it read what was exiled as kept sets (CR 406.1, 608.2c).
    ExileUntil {
        /// Who exiles, and whose library.
        player: PlayerRef,
        /// When they stop.
        stop: ExileStop,
        /// The id the card that ended it is read by: `ObjSet::Moved(found)`.
        found: Option<u8>,
        /// The id the others are read by, and whether the card that ended it is among them.
        rest: Option<(u8, bool)>,
    },
    /// Put the cards a search or look kept in result register `n` on top of
    /// their owner's library (CR 701.23).
    PutFoundOnTop(u8),
    // M1P-2b
    /// `player` reveals the top `n` cards of their library (every one of
    /// them, CR 701.20a), then takes `take` of them passing `pick` to `to`
    /// (onto the battlefield under `player`'s control, CR 110.2a); `rest` go
    /// where it says (CR 401.4).
    RevealArrange {
        /// Who reveals and chooses, and whose library.
        player: PlayerRef,
        /// How many cards from the top.
        n: Value,
        /// What a taken card must be.
        pick: Filter,
        /// How many are taken.
        take: Take,
        /// Where a taken card goes.
        to: Dest,
        /// It enters tapped (only onto the battlefield).
        tapped: bool,
        /// Where the others go.
        rest: Rest,
    },
    // SB-17 (D-LABEL)
    /// The searcher chooses `take` of the cards the [`Library::Search`] with
    /// `into` 0 found (all of them when fewer were found, CR 701.23a); the
    /// chosen go to `to` (`tapped` onto the battlefield under `controller`'s
    /// control, CR 110.2a), the others to `rest` (CR 400.6).
    SplitFound {
        /// How many of the found cards are chosen.
        take: u8,
        /// Where a chosen card goes.
        to: Dest,
        /// It enters tapped (only onto the battlefield).
        tapped: bool,
        /// Who controls it as it enters (only onto the battlefield).
        controller: PlayerRef,
        /// Where the others go.
        rest: Dest,
    },
    /// `player` exiles the top `n` cards of their library face up (CR 401.1,
    /// 406.1, 406.2, 608.2c).
    ExileTop {
        /// Whose library.
        player: PlayerRef,
        /// How many cards from the top.
        n: Value,
    },
    // M1P-1b (D-LABEL append)
    /// `owner` exiles the top `n` cards of their library face up (all of them
    /// when it holds fewer, CR 406.1, 401.2) and `player` may play them until
    /// `until` (CR 601.2, 305.1); the cards stay their owner's (CR 108.3,
    /// 400.3). `cast_only` lets `player` cast them but not play a land of
    /// them; `any_mana` lets mana of any type pay for the cast, `any_colour`
    /// mana of any colour, not {C} (CR 609.4b, 107.4c); not both. `face_down`
    /// exiles them face down, and `player` alone may look at them while they
    /// stay (CR 406.3). `condition`, when set, is a test on the turn the
    /// permission also needs each time the card is played (CR 601.2, 305.1): a
    /// count of a watched tally of the controller at least 1 ("during any turn
    /// you attacked with a token"). All five only with [`HeldUntil::WhileExiled`].
    ExileHeld {
        /// Whose library.
        owner: PlayerRef,
        /// How many cards from the top.
        n: Value,
        /// Who may play the exiled cards.
        player: PlayerRef,
        /// How long they may be played.
        until: HeldUntil,
        /// The cards may be cast but a land of them is not played.
        cast_only: bool,
        /// Mana of any type may be spent to cast them.
        any_mana: bool,
        /// Mana of any colour, not {C}, may be spent to cast them.
        any_colour: bool,
        /// They are exiled face down; only `player` may look at them.
        face_down: bool,
        /// A test on the turn the permission needs, or none.
        condition: Option<Cond>,
    },
    // SIGN: #4369 PR 3, appended
    /// `searcher` searches `owner`'s library for cards that fit together as
    /// `pair` says, none included (CR 701.23b); the found cards go to result
    /// register `into`, as for [`Library::Search`].
    SearchPair {
        /// Who searches and chooses.
        searcher: PlayerRef,
        /// Whose library.
        owner: PlayerRef,
        /// What the found cards must be.
        pair: Pair,
        /// The result register the found cards are kept in.
        into: u8,
    },
    // SIGN: #2913 slice A, appended
    /// `searcher` searches `owner`'s library for up to `max` cards passing
    /// `filter`, where `max` is read once before the search (CR 107.3, 701.23a):
    /// a count below 0 is 0, one above 254 is 254 (255 means any number). A
    /// search of 0 cards finds none and the instruction still ends in the
    /// shuffle that follows it (CR 701.24a). The found cards go to result
    /// register `into`, as for [`Library::Search`].
    SearchUpTo {
        /// Who searches and chooses.
        searcher: PlayerRef,
        /// Whose library.
        owner: PlayerRef,
        /// What a found card must be.
        filter: Filter,
        /// The most cards found, read before the search.
        max: Value,
        /// The found cards have different names (CR 201.2c, 701.23b).
        distinct: bool,
        /// The result register the found cards are kept in.
        into: u8,
    },
    /// Put `from` onto the battlefield under `controller`, tapped if `tapped`,
    /// with optional entering `counters`, and attacking `at` (or the
    /// controller's choice of a player or planeswalker when `None`; CR 508.4,
    /// 506.3, 400.6, 110.2a, 122.6). Appended variant.
    PutAttacking {
        /// What moves onto the battlefield.
        from: Chosen,
        /// Who controls it as it enters.
        controller: PlayerRef,
        /// It enters tapped (CR 614.1d).
        tapped: bool,
        /// Optional entering counter kind and count (CR 122.6).
        counters: Option<(crate::effect::Counter, Value)>,
        /// The player it attacks, or `None` for the controller's choice.
        at: Option<PlayerRef>,
    },
    // SIGN: #5159 batch d, appended
    /// `player` reveals the top `n` cards of their library (CR 701.20a); an opponent
    /// `player` chooses separates them into two piles, either of which may be empty
    /// (CR 700.3, 700.3d); `player` puts one pile into their hand and the other where `rest`
    /// says (CR 401.4: [`Rest::BottomChosen`], an order they choose; [`Rest::Graveyard`]).
    /// The cards stay in the library while they are separated (CR 700.3c).
    RevealPiles {
        /// Whose library, who reveals and chooses a pile.
        player: PlayerRef,
        /// How many cards from the top.
        n: u8,
        /// Where the pile not taken goes: `BottomChosen` or `Graveyard`.
        rest: Rest,
    },
    // SIGN: #3495, appended
    /// [`Library::RevealArrange`] onto the battlefield under `player`'s
    /// control, each card taken entering with `count` counters of `counter`
    /// (CR 701.20a, 110.2a, 122.6, 614.1c).
    RevealArrangeCounters {
        /// Who reveals and chooses, and whose library.
        player: PlayerRef,
        /// How many cards from the top.
        n: Value,
        /// What a taken card must be.
        pick: Filter,
        /// How many are taken.
        take: Take,
        /// It enters tapped.
        tapped: bool,
        /// The kind of counter it enters with.
        counter: Counter,
        /// How many of them.
        count: Value,
        /// Where the others go.
        rest: Rest,
    },
    // SIGN: #3499, appended
    /// [`Library::RevealPiles`] with the roles swapped: `player` separates the revealed cards
    /// into two piles and an opponent chooses one (CR 700.3, 700.3d); `player` puts the
    /// chosen pile into their hand and the other where `rest` says (CR 401.4). Each card in a
    /// pile is still an individual card and the pile is not an object (CR 700.3b).
    RevealPilesChosen {
        /// Whose library, who reveals and separates, and who takes the chosen pile.
        player: PlayerRef,
        /// How many cards from the top.
        n: u8,
        /// Where the pile not taken goes: `BottomChosen` or `Graveyard`.
        rest: Rest,
    },
    // SIGN: #3499, appended
    /// The controller separates a set of objects in any zone into two piles and a player
    /// chooses one (CR 700.3): see [`SeparateSet`].
    SeparateSet(Box<SeparateSet>),
    // SIGN: #5515, appended
    /// The controller may play (only cast when `cast_only`) the single card
    /// `card` names from exile until `until` (CR 305.1, 601.3, 611.2a).
    MayPlayUntil {
        /// The exiled card.
        card: crate::filter::ObjRef,
        /// How long it may be played.
        until: PlayUntil,
        /// Cast only (a land may not be played).
        cast_only: bool,
    },
    // SIGN: #5159 list 098, appended
    /// The controller may play (only cast when `cast_only`) each card in exile
    /// that an ability of the source exiled under `link` (CR 607.2a), only
    /// those the controller owns when `owned`, until `until` (CR 305.1, 601.3,
    /// 611.2a). The cards are the ones linked as the instruction runs.
    MayPlayLinked {
        /// Which link the cards are under.
        link: u8,
        /// How long they may be played.
        until: PlayUntil,
        /// Cast only (a land may not be played).
        cast_only: bool,
        /// Only cards the controller owns.
        owned: bool,
    },
    // SIGN: #7296, appended
    /// [`Library::LookArrange`] at another player's library: the controller looks, takes some of
    /// the cards and says in which order the others go back (CR 701.20e, 608.2d, 401.4); each
    /// card goes to a zone of its owner (CR 400.3).
    LookOther {
        /// Whose library.
        library: PlayerRef,
        /// How many cards from the top.
        n: Value,
        /// What a taken card must be.
        pick: Filter,
        /// How many are taken.
        take: Take,
        /// Where a taken card goes: the graveyard, exile or the top of the library.
        to: Destination,
        /// Where the others go.
        rest: Rest,
    },
    // SIGN: #7296 PR 3, appended
    /// `player` reveals cards from the top of their library, one at a time, until `count` of
    /// them match `filter` or the library has no more (CR 701.20a). The cards revealed stay in
    /// the library (CR 701.20b) and are the instruction's own set, read by a later
    /// `ObjSet::Moved(i)` or `ObjSet::MovedWhere(i, filter)`, as those of
    /// [`Library::RevealTops`] are. A `count` below 1 reveals none (CR 107.1b).
    RevealMatching {
        /// Whose library, and who reveals.
        player: PlayerRef,
        /// What a card that counts must be.
        filter: Filter,
        /// How many such cards end the reveal.
        count: Value,
    },
    // SIGN: #7296 PR 6, appended
    /// Each of `players` reveals the top `n` cards of their library, all at once (CR 101.4,
    /// 701.20a). Every seat sees each, and each stays in the library (CR 701.20b). They are the
    /// instruction's one set, read by a later `ObjSet::Moved(i)` or `ObjSet::MovedWhere(i,
    /// filter)`, as they are wherever they have gone (CR 608.2c, 400.7); an empty library
    /// reveals none.
    RevealTops {
        /// Whose libraries.
        players: PlayerSet,
        /// How many cards of each.
        n: Value,
    },
    // SIGN: #7296 PR 7, appended
    /// `player` reveals one card of their hand chosen at random (CR 701.20a, 701.9b), which
    /// stays there; the set is read as [`Library::RevealTops`]'s is, and an empty hand reveals
    /// none.
    RevealAtRandom {
        /// Whose hand, and who reveals.
        player: PlayerRef,
    },
    // SIGN: #7300, appended
    /// One search of several zones of a player (CR 701.23a): see [`SearchZones`].
    SearchZones(Box<SearchZones>),
    // fam-objects: appended last.
    /// [`Library::ExileTop`], the cards face down: no player may look at them until an effect
    /// says so (CR 406.3).
    ExileTopFaceDown {
        /// Whose library.
        player: PlayerRef,
        /// How many cards from the top.
        n: Value,
    },
}
