//! `gx-ir::effect::play`: a permission to play named cards for a time (CR 601.3, 611.2a).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Filter, ObjSet, PlayerRef};
use crate::flow::Cond;

/// "You may play those cards this turn": the cards and the terms.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayGrant {
    /// The cards, in exile or a graveyard.
    pub cards: ObjSet,
    /// Who may play them, for how long and how.
    pub play: PlayTerms,
}

/// What a permission to play cards says beside which cards they are: each term of the text is a field.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayTerms {
    /// Who may play them; the "you" of the other fields.
    pub player: PlayerRef,
    /// How long.
    pub until: GrantUntil,
    /// Cast only, never played as a land (CR 305.1).
    pub cast_only: bool,
    /// What a cast costs.
    pub price: GrantPrice,
    /// The spells covered (CR 601.3e).
    pub spells: Filter,
    /// Only while this holds.
    pub cond: Option<Cond>,
    /// A spell cast this way is exiled instead of being put into a graveyard (CR 614.1a).
    pub into_exile: bool,
    /// A land played this way enters tapped (CR 614.1d).
    pub tapped: bool,
    /// The player may look at the cards while they are face down in exile (CR 406.3).
    pub look: bool,
    /// How many of the cards it lets the player play.
    pub count: GrantCount,
}

impl PlayTerms {
    /// Each of the cards, played as a land or cast for its own cost, with nothing more said.
    pub const fn plain(player: PlayerRef, until: GrantUntil) -> PlayTerms {
        PlayTerms {
            player,
            until,
            cast_only: false,
            price: GrantPrice::Own,
            spells: Filter::Any,
            cond: None,
            into_exile: false,
            tapped: false,
            look: false,
            count: GrantCount::Each,
        }
    }
}

/// How many of its cards a permission is for (CR 601.3). It has no default: a text that says a
/// number no reader knows is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GrantCount {
    /// Each of them.
    Each,
    /// One of them: once it is played, the others may not be played by this permission.
    One,
}

/// How long a permission lasts (CR 611.2a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GrantUntil {
    /// Until end of turn.
    EndOfTurn,
    /// Until the end of the player's next turn.
    EndOfNextTurn,
    /// Until the player's next end step.
    NextEndStep,
    /// Until the player's next turn.
    NextTurn,
    /// During the player's next turn.
    DuringNextTurn,
    /// For as long as the card stays where it is (CR 400.7).
    WhileThere,
    /// Until the player's next upkeep begins (CR 503.1).
    NextUpkeep,
    /// Until the end of combat on the player's next turn (CR 511.3).
    NextTurnCombatEnds,
    /// Until the player exiles another card with the ability's source (CR 607.2a).
    AnotherExiled,
    /// While the card stays in exile, in each turn that the player attacked with the creature whose
    /// ability exiled it (CR 508.1k, 607.2a).
    TurnsExilerAttacked,
    /// For as long as the player controls the ability's source, which exiled the card (CR 611.2b).
    WhileSourceControlled,
}

/// What a cast by a permission costs (CR 118.9, 609.4b).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GrantPrice {
    /// The card's mana cost.
    Own,
    /// The same, with mana of any type.
    AnyType,
    /// The same, with mana spent as though it were mana of any colour.
    AnyColour,
    /// Nothing in place of the mana cost.
    Free,
    /// The Adventure face's own mana cost, casting the card as an Adventure alone (CR 716.3).
    Adventure,
    /// The card's own cost, and this much generic mana more (CR 601.2f).
    More(u8),
    /// This rather than the mana cost (CR 118.9).
    Instead(Box<crate::change::GivenCost>),
}
