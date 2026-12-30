//! `gx-ir::scoped`: the typed IR: an ability that works from another zone than the battlefield, such as cycling (CR 702.29).
//!
//! A [`Scoped`] wraps one activated ability and names the zone it is
//! activated from: a hand (CR 113.6b: an ability of a card in a hand works
//! only when it says so; cycling does, 702.29a) or its owner's graveyard
//! ("{1}{B}: Return this card from your graveyard to the battlefield", CR
//! 113.6b, 602.2). Any other zone is refused by name in the front end, so no
//! card reaches the IR with one.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::ability::Ability;

/// The zone a scoped ability works from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ScopeZone {
    /// The hand of the card's owner (CR 113.6b, 702.29a).
    Hand,
    /// The graveyard of the card's owner (CR 113.6b, 404.1): an activated
    /// ability that says it works there. Appended (D-LABEL).
    Graveyard,
    /// The command zone or the battlefield (CR 113.6b, 903.6): a triggered
    /// ability that says it works in both. Appended (D-LABEL).
    CommandOrBattlefield,
    /// A hand, or the command zone for a commander its owner has there
    /// (CR 702.49d, 903.3): the activated ability of commander ninjutsu.
    /// Appended (D-LABEL).
    HandOrCommand,
    /// The command zone alone (CR 113.6b, 903.6): a triggered or activated
    /// ability that says it works only there, for a commander its owner has
    /// there. Appended (D-LABEL).
    Command,
    // SIGN: gx-d99c #2898 PR 2 (D-LABEL append)
    /// Exile (CR 113.6b): a triggered ability that says it works while its
    /// card is exiled, as a suspended card's do (CR 702.62).
    Exile,
    /// The stack (CR 113.6b): a static of a spell that says it works there, and raises what the
    /// spells that target it cost.
    Stack,
}

/// An ability that works from a zone other than the battlefield.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Scoped {
    /// Where it works from.
    pub zone: ScopeZone,
    /// Whether it is a cycling ability, typecycling included (CR 702.29a,
    /// 702.29e): paying its cost "cycles" the card, which "when you cycle"
    /// triggers hear (702.29c).
    pub cycling: bool,
    /// The activated ability (CR 602.1).
    pub ability: Ability,
    // #2967 reinforce in any zone (A30)
    /// Whether it is a reinforce ability (CR 702.77a, 702.77b): the ability
    /// exists in every zone, so a filter asking for a card with reinforce
    /// finds it anywhere.
    pub reinforce: bool,
}
