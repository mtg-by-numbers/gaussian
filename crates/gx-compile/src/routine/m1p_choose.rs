//! `gx-compile::routine::m1p_choose`: the M1P-19 lane's compile path, choices
//! made as an instruction resolves (CR 608.2d).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Discard::AnyNumber` | `SET_OP sN, sN, #0`; `FOR_EACH_OBJ rO, #f, #end` over the cards of the controller's hand; `CHOOSE_MAY rM, ctx.controller`; `JUMP_IF_NOT rM, #next`; `SET_ADD sN, rO, #0`; `NEXT`; `MOVE_SET sN, #3, #4` | 701.9a, 701.9b, 608.2d |
//!
//! The controller answers yes or no for each card of their hand in turn, so
//! any subset of it can be chosen, none included (the precedent of
//! `Effect::SacrificeAny`, CR 608.2d). Every card answered yes goes to set
//! register `sN`, and one `MOVE_SET` of cause `Discard` puts them all into
//! their owner's graveyard at once (CR 701.9a). The set the move leaves is the
//! one a later `Count(Moved(i))` reads ("then draw that many cards", CR
//! 608.2c), so it holds the cards discarded, none when none was chosen.
//! Refusals, by name: `engine:discard any in a mana ability`, `engine:discard
//! any in a batch` (the choices suspend the routine) and `engine:discard any
//! beside a set register`.

use crate::filter::Refusal;
use crate::routine::sacrifice::{free_set, record_this_way};
use crate::routine::{
    Compiled, Text, emit_guards, eval_guards, filter_ref, patch_guards, player, set_filter_owner,
};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};

/// The M1P-19 lane's compile path for a shape it does not build.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p choose not built".into())
}

/// Compiles `Discard::AnyNumber` into `t` (module docs).
pub(crate) fn discard_any(c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:discard any in a mana ability".into());
    }
    if t.batched {
        return Err("engine:discard any in a batch".into());
    }
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };
    let zs = set_filter_owner(&hand)?;
    let owner = match zs.owner {
        Some((p, want_eq)) => Some((player(&p, t)?, want_eq)),
        None => None,
    };
    let eval = eval_guards(&zs.guards, c, t)?;
    let f = filter_ref(c, &zs.filter, t.st)?;
    let reg = free_set(t, "discard any")?;
    let (r, may) = (t.reg()?, t.reg()?);
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    let head = t.pc();
    // The exit is patched once the loop's length is known.
    t.lines.push(String::new());
    let skips = emit_guards(r, &zs.excluded, owner, &eval, t)?;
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
    // CR 701.9a: a discarded card goes to its owner's graveyard (zone code
    // 3); the wrong compile sends it to exile (5).
    let to = if crate::toggle::on("discard-any-to-exile") {
        5
    } else {
        3
    };
    t.lines.push(format!("MOVE_SET s{reg}, #{to}, #4"));
    record_this_way(t);
    Ok(())
}
