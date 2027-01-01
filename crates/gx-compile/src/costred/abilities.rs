//! `gx-compile::costred::abilities`: the row of a change in what activated abilities cost (CR 601.2f, 602.2b,
//! 118.7): the one a change of spell costs has, marked [`flag::ABILITIES`], with the sort of ability in `which`.
//!
//! Refused by name: coloured mana, a number that is counted, and a target of any other ability than equip, which has
//! one target, or together with a floor.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Rows, pips_of, who_of};
use crate::filter::{Refusal, Site, Subtypes, fills};
use gx_ir::ability::AbilitySort;
use gx_ir::costred::{CostMod, Priced, Scale};
use gx_ir::filter::Filter;
use gx_prog::costmod::{self, flag};
use gx_prog::spell::{GENERIC, ability_sort};

/// Adds the row of `m`, a change of what abilities cost; `command` is one that works in the command zone.
pub(super) fn row(
    m: &CostMod,
    command: bool,
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let Priced::Abilities { sort, mana } = m.of else {
        return Err("engine:ability cost change".into());
    };
    let pips = pips_of(m)?;
    let coloured = pips
        .iter()
        .enumerate()
        .any(|(i, n)| i != GENERIC && *n != 0);
    let (scale, floor) = m.scale.bare();
    if command || !matches!(scale, Scale::Fixed | Scale::Number(_)) || m.coloured_only || coloured {
        return Err("engine:ability cost change".into());
    }
    let (by_number, tally) = match scale {
        Scale::Fixed => (0, 0),
        Scale::Number(_) if m.increase => return Err("engine:ability cost change".into()),
        Scale::Number(_) => super::number_of(m)?,
        _ => return Err("engine:ability cost change".into()),
    };
    let (of, targeting) = match &m.spells {
        Filter::HasTargetMatching(_) if sort != Some(AbilitySort::Equip) => {
            return Err("engine:ability cost by target".into());
        }
        Filter::HasTargetMatching(of) => (&**of, flag::TARGETING),
        f => (f, 0),
    };
    // CR 601.2f: what a floor keeps is known before the target is (`gx-core` `activate::costs::reduce`).
    if floor != 0 && targeting != 0 {
        return Err("engine:ability cost floor by target".into());
    }
    rows.mods.push(costmod::CostMod {
        flags: who_of(m.who)
            | flag::ABILITIES
            | targeting
            | by_number
            | if m.increase { flag::INCREASE } else { 0 },
        pips,
        // The reader fills what the filter asks of the permanent (CR 607.2d, 109.5).
        filter: crate::filter::compile_with(of, Site::Other, st, fills::UNUSABLE)?,
        which: sort.map_or(0, crate::layout::ability_sort)
            | if mana { ability_sort::MANA } else { 0 },
        tally,
        floor,
        ..costmod::CostMod::NONE
    });
    Ok(())
}
