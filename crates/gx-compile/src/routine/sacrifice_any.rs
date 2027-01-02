//! `gx-compile::routine::sacrifice_any`: the controller sacrifices any number
//! of the permanents of a set, chosen as the effect resolves (CR 701.21a,
//! 608.2d).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `SacrificeAny { players: One(You), set }` | `ADD rK, ctx.controller, #(255 << 8)`; `CHOOSE_OBJS rM, #f, rK`; `MOVE_SET s0, #3, #2` | 701.21a, 608.2d |
//!
//! "Any number of" is one choice of a set, so it is posed as one pick list
//! (`CHOOSE_OBJS` with a count word, gx-core `exec::choice::objs`): the
//! controller picks the permanents one at a time from the permanents they
//! control that pass `set`'s filter (the source is not offered when the set
//! excludes it), then ends the list with done; none is a legal answer (CR
//! 608.2d). The picks land in set register `s0`, and one `MOVE_SET` then
//! sacrifices them all at once (CR 701.21a: a sacrifice moves a permanent to
//! its owner's graveyard; a replacement or a prevention of one member is
//! applied to that member). The set the move leaves is the one a later
//! `Count(Moved(i))` reads ("then draw that many cards", CR 608.2c, 400.7j),
//! so it holds the permanents sacrificed, none when none was chosen. A count
//! word holds at most 255 picks. When an earlier line names `s0`, that set is
//! saved in the first free register around the choice and put back after it,
//! so the choice never overwrites it.
//!
//! A player may sacrifice only a permanent they control (CR 701.21a), so the
//! set's filter conjoins `Filter::Controller(Relation::You)`. Refusals, by
//! name: `engine:sacrifice any in a mana ability`, `engine:sacrifice any in a
//! batch` (the choice suspends the routine, so no simultaneous batch is
//! open), `engine:sacrifice any players` (any chooser but the ability's
//! controller), `engine:sacrifice any set` (any set but a battlefield zone
//! set) and `engine:sacrifice any beside a set register`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::sacrifice::{free_set, record_this_way};
use super::{Compiled, Text, emit_choose_objs_word, filter_ref};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_prog::op::choose_objs;

/// `set`'s filter with `Filter::Controller(Relation::You)` conjoined: the
/// permanents the ability's controller controls and may sacrifice.
fn controlled(set: &ObjSet) -> Option<Filter> {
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
    Some(Filter::AllOf(parts))
}

/// Compiles the sacrifice of any number of `set` by `players` into `t`.
pub(super) fn line(
    players: PlayerSet,
    set: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:sacrifice any in a mana ability".into());
    }
    if t.batched {
        return Err("engine:sacrifice any in a batch".into());
    }
    if players != PlayerSet::One(PlayerRef::You) {
        return Err("engine:sacrifice any players".into());
    }
    let own = controlled(set).ok_or_else(|| Refusal::from("engine:sacrifice any set"))?;
    let f = filter_ref(c, &own, t)?;
    let pick = free_set(t, "sacrifice any")?;
    // The picks always land in `s0`: an earlier set there is parked in `pick`.
    let reg = if pick == 0 {
        0
    } else {
        t.lines.push(format!("SET_OP s{pick}, s0, #1"));
        free_set(t, "sacrifice any")?
    };
    let (k, mask) = (t.reg()?, t.reg()?);
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"): one
    // pick for any count.
    let n = if crate::toggle::on("sacrifice-any-one") {
        1
    } else {
        u8::MAX
    };
    emit_choose_objs_word(k, "ctx.controller", 0, n, choose_objs::PLAIN, c, t);
    t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
    if pick != 0 {
        t.lines.push(format!("SET_OP s{reg}, s0, #1"));
        t.lines.push(format!("SET_OP s0, s{pick}, #1"));
    }
    // "Their total power" is what each had as it last was on the battlefield (CR 608.2h).
    super::results::capture(reg, true, t)?;
    t.lines.push(format!("MOVE_SET s{reg}, #3, #2"));
    record_this_way(t);
    Ok(())
}
