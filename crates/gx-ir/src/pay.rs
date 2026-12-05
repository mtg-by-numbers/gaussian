//! `gx-ir::pay`: the typed IR: payments made as an instruction resolves (CR 118.1, 118.12, 608.2c).
//!
//! "You may pay [cost]. If you do, [effect]." is a [`Pay`] followed by an
//! `If` on `Cond::Paid` (`crate::flow`): the controller is asked whether to
//! pay when the cost can be paid now, pays it as the effect resolves, and
//! the `If` reads whether it was paid.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::cost::Cost;
use crate::filter::PlayerRef;

/// One optional payment by the ability's controller (CR 118.12).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pay {
    /// What is paid: mana, a sacrifice, a discard or life (CR 118.1).
    pub cost: Cost,
}

/// A payment by `payer`, a player other than the ability's controller
/// (CR 118.12): the payer is asked, and pays, as [`Pay`]'s controller is.
/// "Counter target spell unless its controller pays {2}" is a `PayBy`
/// whose payer is the target's controller, followed by an `If` on
/// `Not(Cond::Paid)`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PayBy {
    /// Who pays: the player asked and whose resources pay (CR 118.12).
    pub payer: PlayerRef,
    /// What is paid.
    pub pay: Pay,
    /// The payment is not optional (no yes-or-no is posed; `Cond::Paid`
    /// says whether it was paid), as [`crate::effect::Effect::PayMust`].
    pub must: bool,
}
