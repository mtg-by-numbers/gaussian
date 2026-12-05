//! `gx-compile::routine::sacrifice_any`: the controller sacrifices any number
//! of the permanents of a set, chosen as the effect resolves (CR 701.21a,
//! 608.2d).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `SacrificeAny { players: One(You), set }` | `SET_OP sN, sN, #0`; `FOR_EACH_OBJ rO, #f, #end` over `set` and the permanents the controller controls; `CHOOSE_MAY rM, ctx.controller`; `JUMP_IF_NOT rM, #next`; `SET_ADD sN, rO, #0`; `NEXT`; `MOVE_SET sN, #3, #2` | 701.21a, 608.2d |
//!
//! The controller answers yes or no for each permanent of the set in turn, so
//! any subset of it can be chosen, zero included: a choice of any number is a
//! choice of each permanent's membership (the precedent of
//! `Effect::TapAnyNumber`, CR 701.26a). The chosen permanents go to set
//! register `sN`, the first no earlier line names, and one `MOVE_SET` then
//! sacrifices them all at once (CR 701.21a: a sacrifice moves a permanent to
//! its owner's graveyard; a replacement or a prevention of one member is
//! applied to that member). The set the move leaves is the one a later
//! `Count(Moved(i))` reads ("then draw that many cards", CR 608.2c, 400.7j),
//! so it holds the permanents sacrificed, none when none was chosen.
//!
//! A player may sacrifice only a permanent they control (CR 701.21a), so the
//! loop's filter conjoins `Filter::Controller(Relation::You)` into the
//! set's own. Refusals, by name: `engine:sacrifice any in a mana ability`,
//! `engine:sacrifice any in a batch` (the choices suspend the routine, so no
//! simultaneous batch is open), `engine:sacrifice any players` (any chooser
//! but the ability's controller), `engine:sacrifice any set` (any set but a
//! battlefield zone set) and `engine:sacrifice any beside a set register`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::sacrifice::{free_set, record_this_way};
use super::{Compiled, Text, emit_guards, eval_guards, filter_ref, patch_guards, set_filter_owner};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};

/// `set`'s filter with `Filter::Controller(Relation::You)` conjoined: the
/// permanents the ability's controller controls and may sacrifice.
fn controlled(set: &ObjSet) -> Option<ObjSet> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return None;
    };
    let mut parts = match filter {
        Filter::AllOf(v) => v.clone(),
        other => vec![other.clone()],
    };
    parts.push(Filter::Controller(Relation::You));
    Some(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(parts),
    })
}

/// Compiles the sacrifice of any number of `set` by `players` into `t`.
pub(super) fn line(
    players: PlayerSet,
    set: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:sacrifice any in a mana ability".into());
    }
    if t.batched {
        return Err("engine:sacrifice any in a batch".into());
    }
    if players != PlayerSet::One(PlayerRef::You) {
        return Err("engine:sacrifice any players".into());
    }
    let own = controlled(set).ok_or_else(|| Refusal::from("engine:sacrifice any set"))?;
    // A set of the battlefield has no owner and is no event group, so the
    // loop's guards are the set's own excluded objects and comparisons.
    let zs = set_filter_owner(&own)?;
    let eval = eval_guards(&zs.guards, c, t)?;
    let f = filter_ref(c, &zs.filter, t.st)?;
    let reg = free_set(t, "sacrifice any")?;
    let (r, may) = (t.reg()?, t.reg()?);
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    let head = t.pc();
    // The exit is patched once the loop's length is known.
    t.lines.push(String::new());
    let skips = emit_guards(r, &zs.excluded, None, &eval, t)?;
    t.lines.push(format!("CHOOSE_MAY r{may}, ctx.controller"));
    let no = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("SET_ADD s{reg}, r{r}, #0"));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
    }
    if let Some(l) = t.lines.get_mut(no) {
        *l = format!("JUMP_IF_NOT r{may}, #{next}");
    }
    patch_guards(&skips, next, t);
    t.lines.push(format!("MOVE_SET s{reg}, #3, #2"));
    record_this_way(t);
    Ok(())
}
