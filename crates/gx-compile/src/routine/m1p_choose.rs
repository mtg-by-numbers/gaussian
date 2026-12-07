//! `gx-compile::routine::m1p_choose`: the M1P-19 lane's compile path, choices
//! made as an instruction resolves (CR 608.2d).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Discard::AnyNumber` | `ADD rK, ctx.controller, #UPTO`; `CHOOSE_HAND rN, #f, rK` over the cards of the controller's hand; `MOVE_SET sN, #3, #4` | 701.9a, 701.9b, 608.2d |
//!
//! "Any number" is one choice of a set: `CHOOSE_HAND` with the "up to" bit and
//! no count poses one pick list of the cards in the controller's hand, ended by
//! done, none included (the precedent of `Effect::SacrificeAny`, CR 608.2d).
//! The picks land in set register `rN`, and one `MOVE_SET` of cause `Discard`
//! puts them all into their owner's graveyard at once (CR 701.9a). The set the
//! move leaves is the one a later `Count(Moved(i))` reads ("then draw that many
//! cards", CR 608.2c), so it holds the cards discarded, none when none was
//! chosen. Refusals, by name: `engine:discard any in a mana ability`,
//! `engine:discard any in a batch` (the choice suspends the routine) and
//! `engine:discard any beside a set register`.

use crate::filter::Refusal;
use crate::routine::sacrifice::{free_set, record_this_way};
use crate::routine::{Compiled, Text, filter_ref_regs, set_filter_owner};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};

/// The seat word's "up to" bit with no count: any number of the hand (gx-core
/// `exec::choice`).
const UPTO: u32 = 1 << 13;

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
    if !zs.excluded.is_empty() || !zs.guards.is_empty() {
        return Err("engine:discard any set".into());
    }
    let reg = free_set(t, "discard any")?;
    let f = filter_ref_regs(c, &zs.filter, t)?;
    let k = t.reg()?;
    // The count word is "up to" with no count: any number of the hand (gx-core
    // `exec::choice`), one pick list ended by done, none legal (CR 608.2d).
    t.lines.push(format!("ADD r{k}, ctx.controller, #{UPTO}"));
    t.lines.push(format!("CHOOSE_HAND r{reg}, {f}, r{k}"));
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
