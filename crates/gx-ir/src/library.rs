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
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::Destination;
use crate::filter::{Filter, ObjSet, PlayerRef, PlayerSet};
use crate::value::Value;

/// The objects a [`Library::Put`] moves.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Chosen {
    /// The cards a [`Library::Search`] with this `into` found.
    Selected(u8),
    /// Any object set the engine already lowers.
    Set(ObjSet),
}

/// Where a [`Library::Put`] puts its objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dest {
    /// Onto the battlefield (CR 400.6, 110.2a).
    Battlefield,
    /// To a zone, as a plain move.
    Zone(Destination),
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
}
