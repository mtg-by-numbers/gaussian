//! `gx-front::lower::keyword_act::ascend`: `KeywordAction::Ascend`, the spell
//! ability of an instant or sorcery (CR 702.131a): the designation goes to a
//! controller with enough permanents who lacks it.
//!
//! It lowers to an `If` over a count of the permanents you control, read when
//! the instruction runs, around `KeywordAct::GetCitysBlessing`; one who has the
//! blessing gets nothing more. A permanent's ascend is a static ability
//! (`mech::unit`, CR 702.131b). An actor other than the spell's controller
//! refuses `shape:ascend actor`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::is_you;
use crate::json::Value;
use crate::lower::{Refusal, shape};
use crate::toggle::on;
use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// "Ascend" as a spell's instruction (CR 702.131a).
pub(super) fn lower(actor: &Value) -> Result<Vec<Effect>, Refusal> {
    if !is_you(actor) {
        return Err(shape("ascend actor"));
    }
    // Mutant: the spell's own ascend does nothing.
    if on("ascend-spell-does-nothing") {
        return Ok(Vec::new());
    }
    let get = Effect::KeywordAct(Box::new(KeywordAct::GetCitysBlessing(PlayerRef::You)));
    // Mutant: the permanents are not counted.
    if on("ascend-spell-without-a-count") {
        return Ok(vec![get]);
    }
    let mine = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Controller(Relation::You)]),
    };
    Ok(vec![Effect::If {
        cond: Cond::Compare(Num::Count(Box::new(mine)), Cmp::Ge, Num::Fixed(10)),
        then: vec![get],
        otherwise: Vec::new(),
    }])
}
