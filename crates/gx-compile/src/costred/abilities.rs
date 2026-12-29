//! `gx-compile::costred::abilities`: the row of a change in what activated abilities cost (CR 601.2f, 602.2b,
//! 118.7): the one a change of spell costs has, marked [`flag::ABILITIES`], with the sort of ability in `which`.
//!
//! Refused by name: a change that a mana ability would meet (`engine:cost of a mana ability`), whose payment does
//! not ask it; coloured mana, a number that is counted, and a target of any other ability than equip, which has one
//! target.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Rows, pips_of, who_of};
use crate::filter::{Refusal, Site, Subtypes, fills};
use gx_ir::ability::AbilitySort;
use gx_ir::costred::{CostMod, Priced, Scale};
use gx_ir::filter::Filter;
use gx_prog::costmod::{self, flag};
use gx_prog::spell::GENERIC;

/// Adds the row of `m`, a change of what abilities cost; `command` is one that works in the command zone.
pub(super) fn row(
    m: &CostMod,
    command: bool,
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let Priced::Abilities { sort, mana: false } = m.of else {
        return Err("engine:cost of a mana ability".into());
    };
    let pips = pips_of(m)?;
    let coloured = pips
        .iter()
        .enumerate()
        .any(|(i, n)| i != GENERIC && *n != 0);
    if command || m.scale != Scale::Fixed || m.coloured_only || coloured {
        return Err("engine:ability cost change".into());
    }
    let (of, targeting) = match &m.spells {
        Filter::HasTargetMatching(_) if sort != Some(AbilitySort::Equip) => {
            return Err("engine:ability cost by target".into());
        }
        Filter::HasTargetMatching(of) => (&**of, flag::TARGETING),
        f => (f, 0),
    };
    rows.mods.push(costmod::CostMod {
        flags: who_of(m.who)
            | flag::ABILITIES
            | targeting
            | if m.increase { flag::INCREASE } else { 0 },
        pips,
        // The reader fills what the filter asks of the permanent (CR 607.2d, 109.5).
        filter: crate::filter::compile_with(of, Site::Other, st, fills::UNUSABLE)?,
        which: sort.map_or(0, crate::layout::ability_sort),
        ..costmod::CostMod::NONE
    });
    Ok(())
}
