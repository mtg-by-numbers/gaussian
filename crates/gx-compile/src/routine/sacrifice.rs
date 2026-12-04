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
//! (`#2`). When an earlier line already names `s0` (a search, an earlier
//! sacrifice or another mode's), the picks go to the first set register no
//! line names instead (`CHOOSE_OBJ rN` and `MOVE_SET sN`). For `Opponents(You)`, `Filter::Controller(Relation::Opponent)` is
//! conjoined into the filter so the spell's controller has no candidate
//! (CR 109.5, 102.3).
//! Refusals: `engine:sacrifice in a mana ability`, `engine:sacrifice choice in a batch`,
//! `engine:<instruction> beside a set register` (every set register named;
//! [`free_set`]'s, so each caller names itself), `engine:sacrifice players`,
//! and `engine:sacrifice set`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, each_obj, filter_ref, player};
use crate::filter::Refusal;
use gx_ir::effect::{Destination, Effect};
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

/// Whether an earlier line of the routine names set register `i`: as `sN`,
/// as a `CHOOSE_OBJ`'s delivery register `rN`, or (for `s0`) through
/// `SEARCH`, which writes it.
fn names_set(t: &Text<'_>, i: u8) -> bool {
    let s = format!("s{i}");
    let choose = format!("CHOOSE_OBJ r{i},");
    t.lines.iter().any(|l| {
        l.starts_with(&choose)
            || (i == 0 && l.starts_with("SEARCH "))
            || l.split(|ch: char| !ch.is_ascii_alphanumeric())
                .any(|w| w == s)
    })
}

/// The set register a choice's picks go to: `s0`, or, when an earlier line
/// already names it, the first set register no line names, so a set an
/// earlier instruction filled is never overwritten (CR 608.2c: each
/// instruction acts on its own objects). Asked by every choice-based
/// instruction, `what` naming it in the refusal (`sacrifice`,
/// `put from hand`) when every set register is taken.
pub(super) fn free_set(t: &Text<'_>, what: &str) -> Result<u8, Refusal> {
    (0..MAX_SET)
        .find(|&i| !names_set(t, i))
        .ok_or_else(|| format!("engine:{what} beside a set register"))
}

/// Set registers a routine may name (`s0` to `s5`, `effects::sets`).
const MAX_SET: u8 = 6;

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
    let set_reg = free_set(t, "sacrifice")?;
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
    t.lines.push(format!("CHOOSE_OBJ r{set_reg}, {f}, {seat}"));
    t.lines.push(format!("MOVE_SET s{set_reg}, #3, #2"));
    Ok(())
}

/// Compiles an `Effect::ChooseMove` instruction `e` into `t` (CR 608.2d,
/// 400.3): the player picks one permanent of `set` they control with
/// `CHOOSE_OBJ`, and `MOVE_SET` sends the pick to its owner's hand. Only the
/// ability's controller chooses, only to the hand, and only among a shared
/// battlefield set; any other shape refuses by name.
pub(super) fn choose_move(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Effect::ChooseMove { player, set, to } = e else {
        return Ok(());
    };
    if !c.adds.is_empty() {
        return Err("engine:choose move in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose move in a batch".into());
    }
    if *player != PlayerRef::You || *to != Destination::Hand {
        return Err("engine:choose move shape".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err("engine:choose move set".into());
    };
    let set_reg = free_set(t, "choose move")?;
    let f = filter_ref(c, filter, t.st)?;
    let seat = super::player(player, t)?;
    t.lines.push(format!("CHOOSE_OBJ r{set_reg}, {f}, {seat}"));
    t.lines.push(format!("MOVE_SET s{set_reg}, #1, #0"));
    Ok(())
}
