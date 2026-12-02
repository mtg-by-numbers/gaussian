//! `gx-compile::routine::sacrifice`: sacrificing permanents (CR 701.21a, 101.4) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Sacrifice { players: All, set, one: true }` | `LOAD rK, #255`; `CHOOSE_OBJ r0, #f, rK`; `MOVE_SET s0, #3, #2` | 701.21a, 101.4 |
//! | `Sacrifice { players: One(p), set, one: true }` | `CHOOSE_OBJ r0, #f, seat`; `MOVE_SET s0, #3, #2` | 701.21a |
//! | `Sacrifice { players: All, set, one: false }` | `BATCH_OPEN`; `FOR_EACH_OBJ r, #f, #end`; `MOVE r, #3, #2`; `NEXT`; `BATCH_CLOSE` | 701.21a, 101.4 |
//!
//! Choice-based sacrifice (`one: true`) poses an `OBJECT` choice through
//! `CHOOSE_OBJ` (APNAP when `All` via seat `#255`, or a single seat for
//! `One(p)`), which delivers all picks into set register `s0`, then moves
//! them to their owners' graveyards at once with cause `Sacrifice` (`#2`).
//! Refusals: `engine:sacrifice in a mana ability`, `engine:sacrifice choice in a batch`,
//! `engine:sacrifice beside a set register`, `engine:sacrifice players`, and
//! `engine:sacrifice set`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, each_obj, filter_ref, player};
use crate::filter::Refusal;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjSet, PlayerSet, Zone};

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
    if !matches!(players, PlayerSet::All | PlayerSet::One(_)) {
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
    let f = filter_ref(c, filter, t.st)?;
    let seat = match players {
        PlayerSet::All => {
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
