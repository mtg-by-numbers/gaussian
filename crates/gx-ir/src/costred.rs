//! `gx-ir::costred`: the typed IR: increases and reductions of what spells and activated abilities cost (CR 601.2f,
//! 602.2b, 118.7).
//!
//! A [`CostMod`] is one static ability of a permanent that makes the spells
//! of some players cost more or less: "spells of a kind you cast cost {N}
//! less", "spells your opponents cast cost {N} more". Its amounts are
//! constants, or scaled by a count the [`Scale`] names; any other amount that
//! counts something is refused when lowering. One about activated abilities is the same change with other things
//! in it ([`Priced::Abilities`]).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::ability::AbilitySort;
use crate::effect::{Counter, Mana};
use crate::filter::Filter;

/// Whose spells a [`CostMod`] changes, relative to the ability's controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Who {
    /// "You" (CR 109.5): spells its controller casts.
    You,
    /// "Your opponents": spells any other seat casts (CR 102.3).
    Opponents,
    /// Every player's spells.
    All,
}

/// What a [`CostMod`] changes the cost of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priced {
    /// Spells: [`CostMod::spells`] says which.
    #[default]
    Spells,
    /// Activated abilities (CR 602.2b): [`CostMod::spells`] is what their source must be, or with
    /// [`Filter::HasTargetMatching`] what they target.
    Abilities {
        /// Of this sort alone.
        sort: Option<AbilitySort>,
        /// Mana abilities too (CR 605.1a).
        mana: bool,
    },
}

/// How a [`CostMod`]'s [`CostMod::pips`] are scaled (CR 601.2f).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scale {
    /// Applied once (a constant amount).
    #[default]
    Fixed,
    /// Multiplied by the number of counters of this kind on the ability's
    /// source permanent (CR 601.2f, 122.1).
    PerSourceCounter(Counter),
    /// Multiplied by the number of counters of this kind the caster, its controller, has
    /// (CR 601.2f, 122.1). `Who::You` only.
    PerPlayerCounter(Counter),
    // #2733 granted affinity (D-LABEL append)
    /// Multiplied by the number of permanents of this card type the caster
    /// controls when the cost is set (CR 601.2f, 702.41a: "spells you cast have
    /// affinity for artifacts").
    PerControlled(crate::filter::CardType),
    // #4802 cost reduction by the commander casts (D-LABEL append)
    /// Multiplied by the times the caster cast a commander from the command
    /// zone this game, both commanders added, the cast being paid for not yet
    /// among them (CR 903.8, 601.2f, 601.2i).
    PerCommanderCast,
    // #2733 granted convoke (D-LABEL append)
    /// Grants convoke to matching spells (CR 702.51a, 613.1f); `pips` is empty.
    GrantConvoke,
    // #2733 granted improvise (D-LABEL append)
    /// Grants improvise to matching spells (CR 702.126a, 613.1f); `pips` is empty.
    GrantImprovise,
    /// Grants delve to matching spells (CR 702.66a, 613.1f); `pips` is empty.
    GrantDelve,
    // #4367 static cost reduction counted by permanents (D-LABEL append)
    /// Multiplied by the battlefield objects that match this set, with the
    /// ability's controller as "you" (CR 601.2f, 118.7a: "spells you cast cost
    /// {1} less for each creature you control"). Reductions of `Who::You` only.
    PerCounted(Box<crate::filter::ObjSet>),
    /// Multiplied by this number, with the ability's controller as "you" (CR 601.2f): found each
    /// time a cost is set for a static ability of a permanent, and once, as the effect is made, for
    /// an ability that an effect gives a player (CR 608.2h). Reductions of `Who::You` only.
    Number(crate::value::Value),
    /// A reduction that cannot reduce the whole mana cost below `floor` while there is a cost to
    /// reduce (CR 601.2f): the scale it multiplies, and the floor in mana.
    Floored(Box<Scale>, u8),
}

impl Scale {
    /// The scale itself and its floor, 0 for none (CR 601.2f).
    #[must_use]
    pub fn bare(&self) -> (&Scale, u8) {
        match self {
            Scale::Floored(inner, floor) => {
                let (bare, inner_floor) = inner.bare();
                (bare, (*floor).max(inner_floor))
            }
            s => (s, 0),
        }
    }
}

/// A static ability's change to the cost of spells or of activated abilities (CR 601.2f, 602.2b, 118.7).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CostMod {
    /// What it changes the cost of.
    pub of: Priced,
    /// Whose spells it changes, or the abilities that who activates.
    pub who: Who,
    /// What each changed spell must be (CR 109.2), or each source of a changed ability.
    pub spells: Filter,
    /// The change: `None` is generic mana, `Some` a coloured type; counts
    /// are constants (multiplied according to [`Self::scale`]).
    pub pips: Vec<(Option<Mana>, u8)>,
    /// Costs more (CR 118.7a to 118.7d apply to a reduction only) rather than less.
    pub increase: bool,
    /// How [`Self::pips`] are scaled (CR 601.2f).
    pub scale: Scale,
    /// A reduction that lowers coloured mana only (CR 601.2f, 118.7): what
    /// is past the coloured mana of the cost is lost, not taken from generic.
    pub coloured_only: bool,
    /// It changes the cost only while this holds (CR 611.3a, 601.2f): "during your turn".
    pub cond: Option<crate::statics::StaticCond>,
}
