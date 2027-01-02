//! `gx-compile::routine::keyword_act::suspect`: suspect and its end (CR 701.60a to 701.60d) as
//! routine ops, one per object of the set (CR 608.2f).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::filter::ObjSet;

/// `UNDESIGNATE`'s id of suspect (`gx_core::control::combat::require::OBJ_SUSPECT`).
const OBJ_SUSPECT: u8 = 11;

/// `ADD_EFFECT part, o` for each object of `s`: a record of the two marked parts
/// (`crate::effects::suspect`) that lasts while the object stays on the battlefield.
pub(super) fn suspect(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:suspect in a mana ability".into());
    }
    let part = crate::effects::next_part(t)?;
    let (alone, dur) = (t.batched, crate::effects::WHILE_ON_BATTLEFIELD);
    super::super::each_obj(s, alone, false, t, c, |o| {
        format!("ADD_EFFECT #{part}, {o}, #{dur}")
    })
}

/// `UNDESIGNATE o, #OBJ_SUSPECT` for each object of `s` (CR 701.60a): one that is not suspected
/// stays as it is.
pub(super) fn unsuspect(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:suspect in a mana ability".into());
    }
    // Wrong compile: the designation stays.
    if crate::toggle::on("unsuspect-does-nothing") {
        return Ok(());
    }
    let alone = t.batched;
    super::super::each_obj(s, alone, false, t, c, |o| {
        format!("UNDESIGNATE {o}, #{OBJ_SUSPECT}")
    })
}
