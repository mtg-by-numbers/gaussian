//! `gx-ir::discard`: the typed IR: discarding cards (CR 701.9), as an instruction and as a trigger event.
//!
//! [`Discard::Cards`] is the instruction ("target player discards two
//! cards", "discard your hand"): each player of a set discards a number of
//! cards from their hand. The discarding player chooses the cards unless the
//! effect says otherwise (CR 701.9b); a player with fewer cards than the
//! number discards what they have (CR 701.9a, 101.3). `random` marks a
//! discard at random (CR 701.9b); the lowering refuses it until the engine
//! can draw from the chance source at that op.
//!
//! "Discard your hand" is [`Discard::Cards`] of the count of cards in that
//! hand: the count reaches every card, so no choice is posed.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::PlayerSet;
use crate::value::Value;

/// A discard instruction (CR 701.9).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Discard {
    /// Each player of `players` discards `count` cards from their hand
    /// (CR 701.9a); at random when `random` (CR 701.9b).
    Cards {
        /// Who discards.
        players: PlayerSet,
        /// How many cards.
        count: Value,
        /// The cards are chosen at random, not by the discarding player.
        random: bool,
    },
    // M1P-19 (IR 70)
    /// The ability's controller discards any number of cards from their
    /// hand, chosen as the instruction runs (CR 701.9b, 608.2d): none, some
    /// or all. A later `ObjSet::Moved` of this instruction's index reads the
    /// cards discarded ("then draw that many", CR 608.2c).
    AnyNumber,
    // #2947 (D-LABEL append)
    /// Discard the specific cards of the set from their owners' hands
    /// (CR 701.9a).
    Objects(crate::filter::ObjSet),
    // #3755 (D-LABEL append)
    /// `from` reveals their hand (when `reveal`; otherwise `chooser` looks at
    /// it, CR 701.20a, 701.20e), `chooser` chooses `count` cards matching
    /// `filter` from it (as many as possible, CR 608.2d, 609.3), and `from`
    /// discards them (CR 701.9a).
    ChosenFromHand {
        /// Who chooses the cards to discard.
        chooser: crate::filter::PlayerRef,
        /// Whose hand is revealed or looked at, and who discards.
        from: crate::filter::PlayerRef,
        /// What a chosen card must match.
        filter: crate::filter::Filter,
        /// How many cards to choose (as many as possible, CR 609.3).
        count: u8,
        /// `true` for reveal to all players (CR 701.20a); `false` for look at
        /// by `chooser` only (CR 701.20e).
        reveal: bool,
    },
    // #7299 (D-LABEL append)
    /// `player` chooses cards of their own hand that match `filter`, as the
    /// instruction runs, and discards them together (CR 608.2d, 701.9b):
    /// `n` cards, or as many as they can (CR 609.3); up to `n`, none included,
    /// when `upto`. An `n` of 255 with `upto` is any number. A later
    /// `ObjSet::Moved` of this instruction's index reads the cards discarded.
    Picked {
        /// Who chooses and discards.
        player: crate::filter::PlayerRef,
        /// What a chosen card must match.
        filter: crate::filter::Filter,
        /// How many cards at most.
        n: u8,
        /// Fewer than `n` may be chosen.
        upto: bool,
    },
    /// `player` chooses `keep` cards of their hand, or as many as they can,
    /// and discards the rest (CR 608.2d, 609.3, 701.9a).
    AllBut {
        /// Who chooses and discards.
        player: crate::filter::PlayerRef,
        /// How many cards stay in the hand.
        keep: Value,
    },
    /// `from` shows cards of their hand, `chooser` chooses among the cards
    /// shown, and `from` discards those chosen (CR 608.2d, 609.3, 701.9a). It
    /// says what [`Discard::ChosenFromHand`] cannot: a part of the hand
    /// (`shown` is `Some`), a count that is not a fixed number, or a choice
    /// that may take fewer (`upto`). A whole hand with a fixed, compulsory
    /// count is always `ChosenFromHand`, never this.
    ChosenFromShown {
        /// Who chooses the cards to discard.
        chooser: crate::filter::PlayerRef,
        /// Whose hand it is: who picks the cards shown, and who discards.
        from: crate::filter::PlayerRef,
        /// How many cards `from` picks to show, or as many as they have;
        /// `None` is the whole hand.
        shown: Option<Value>,
        /// What a chosen card must match.
        filter: crate::filter::Filter,
        /// How many cards to choose, or as many as there are.
        count: Value,
        /// Fewer than `count` may be chosen, none included.
        upto: bool,
        /// Shown to every player (CR 701.20a); else to `chooser` only
        /// (CR 701.20e).
        reveal: bool,
    },
}
