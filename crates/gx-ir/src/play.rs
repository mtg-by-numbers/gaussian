//! `gx-ir::play`: casting or playing cards during a resolution (CR 608.2g, 118.9, 305.2).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Filter, ObjSet, PlayerRef};
use crate::value::Value;

/// Cast `count` objects of `set` during a resolution, without paying their
/// mana costs when `free` (CR 608.2g, 118.9).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayCards {
    /// Candidate objects to cast.
    pub set: ObjSet,
    /// Copies of the cards of `set` are the candidates, this many of each, and not the cards
    /// (CR 707.12): "copy that card. You may cast the copy".
    pub copies: Option<Value>,
    /// Without paying their mana costs (CR 118.9).
    pub free: bool,
    /// For this cost rather than their mana costs (CR 118.9); never beside `free`.
    pub instead: Option<crate::change::GivenCost>,
    /// Who casts, and is asked: the controller of the effect, or the player it names ("they may cast it").
    pub by: PlayerRef,
    /// How many objects to cast.
    pub count: u8,
    /// "If that spell would be put into a graveyard, exile it instead" (CR 614.1a), of a spell that is
    /// one of these as it is cast; `None` for no spell.
    pub into_exile: Option<Filter>,
    /// "You may play it", not "cast it": a land among them counts while its player has a land play left (CR
    /// 305.2, 305.3, 601.1).
    pub plays: bool,
    /// Mana of any type can be spent to cast the spell (CR 609.4b).
    pub any_mana_type: bool,
    /// Optional spell-face filter when `set` itself cannot carry one (`ObjSet::One`, `ObjSet::Top`; CR 601.3e).
    pub spell_filter: Option<Filter>,
}
