//! `gx-compile::routine::sacrifice`: sacrificing permanents (CR 701.21a, 101.4, 102.3) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Sacrifice { players: All, set, one: true }` | `LOAD rK, #255`; `CHOOSE_OBJ r0, #f, rK`; `MOVE_SET s0, #3, #2` | 701.21a, 101.4 |
//! | `Sacrifice { players: Opponents(You), set, one: true }` | `LOAD rK, #255`; `CHOOSE_OBJ r0, #f', rK`; `MOVE_SET s0, #3, #2` (`f' = f` and opponent controls) | 701.21a, 101.4, 102.3 |
//! | `Sacrifice { players: One(p), set, one: true }` | `CHOOSE_OBJ r0, #f, seat`; `MOVE_SET s0, #3, #2` | 701.21a |
//! | `Sacrifice { players: All, set, one: false }` | `BATCH_OPEN`; `FOR_EACH_OBJ r, #f, #end`; `MOVE r, #3, #2`; `NEXT`; `BATCH_CLOSE` | 701.21a, 101.4 |
//!
//! Choice-based sacrifice (`one: true`) poses an `OBJECT` choice through
//! `CHOOSE_OBJ` (APNAP when `All` or `Opponents(You)` via seat `#255`, or a
//! single seat for `One(p)`), which delivers all picks into set register `s0`,
//! then moves them to their owners' graveyards at once with cause `Sacrifice`
//! (`#2`). For `Opponents(You)`, `Filter::Controller(Relation::Opponent)` is
//! conjoined into the filter so the spell's controller has no candidate
//! (CR 109.5, 102.3).
//! Refusals: `engine:sacrifice in a mana ability`, `engine:sacrifice choice in a batch`,
//! `engine:sacrifice beside a set register`, `engine:sacrifice players`, and
//! `engine:sacrifice set`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, each_obj, filter_ref, player};
use crate::filter::Refusal;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};

/// Conjoins `Filter::Controller(Relation::Opponent)` into `f`, flattening
/// when `f` is already `Filter::AllOf` (CR 102.3, 109.5).
fn with_opponent(f: &Filter) -> Filter {
    let mut parts = match f {
        Filter::AllOf(v) => v.clone(),
        other => vec![other.clone()],
    };
    parts.push(Filter::Controller(Relation::Opponent));
    Filter::AllOf(parts)
}

/// Whether an earlier line of the routine uses set register `s0` (explicitly
/// or through `SEARCH`, which writes `s0`).
fn uses_set(t: &Text<'_>) -> bool {
    t.lines
        .iter()
        .any(|l| l.contains(" s0,") || l.starts_with("SEARCH "))
}

/// Compiles an `Effect::Sacrifice` instruction `e` into `t`.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Effect::Sacrifice { players, set, one } = e else {
        return Ok(());
    };
    if !c.adds.is_empty() {
        return Err("engine:sacrifice in a mana ability".into());
    }
    if !*one {
        return match players {
            PlayerSet::All => {
                let ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    ..
                } = set
                else {
                    return Err("engine:sacrifice set".into());
                };
                each_obj(set, t.batched, true, t, c, |o| format!("MOVE {o}, #3, #2"))
            }
            PlayerSet::One(_) | PlayerSet::Opponents(_) => Err("engine:sacrifice players".into()),
        };
    }
    if t.batched {
        return Err("engine:sacrifice choice in a batch".into());
    }
    if uses_set(t) {
        return Err("engine:sacrifice beside a set register".into());
    }
    if !matches!(
        players,
        PlayerSet::All | PlayerSet::One(_) | PlayerSet::Opponents(PlayerRef::You)
    ) {
        return Err("engine:sacrifice players".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err("engine:sacrifice set".into());
    };
    let opp_filter;
    let chosen_filter = if matches!(players, PlayerSet::Opponents(PlayerRef::You)) {
        opp_filter = with_opponent(filter);
        &opp_filter
    } else {
        filter
    };
    let f = filter_ref(c, chosen_filter, t.st)?;
    let seat = match players {
        PlayerSet::All | PlayerSet::Opponents(PlayerRef::You) => {
            let k = t.reg()?;
            t.lines.push(format!("LOAD r{k}, #255"));
            format!("r{k}")
        }
        PlayerSet::One(p) => player(p, t)?,
        PlayerSet::Opponents(_) => return Err("engine:sacrifice players".into()),
    };
    t.lines.push(format!("CHOOSE_OBJ r0, {f}, {seat}"));
    t.lines.push("MOVE_SET s0, #3, #2".into());
    Ok(())
}
