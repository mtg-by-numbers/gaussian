//! `gx-ir::each`: the typed IR: an instruction done for each object of a set (CR 608.2c, 608.2f).
//!
//! A [`ForEachObj`] runs its body once for each member of a set, which is found once, as the
//! instruction begins (CR 608.2h); inside the body, [`ObjRef::Bound`](crate::filter::ObjRef)
//! with the loop's `binding` names the member the body is at. What the passes make, move or
//! deal happens at once (CR 608.2f).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md#set-registers); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::Effect;
use crate::filter::ObjSet;

/// An instruction done for each object of a set.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ForEachObj {
    /// The number the body's `ObjRef::Bound` names this loop's object by.
    pub binding: u8,
    /// The objects. Over what an earlier step moved (`Moved`, `MovedWhere`), the body reads
    /// each member's controller as it last existed before the move (CR 608.2h).
    pub set: ObjSet,
    /// The effects done for each object, in order.
    pub body: Vec<Effect>,
}
