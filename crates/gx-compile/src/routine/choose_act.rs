//! `gx-compile::routine::choose_act`: `Effect::ChooseAct`, a player chooses `n`
//! permanents they control and the whole choice is acted on at once
//! (CR 608.2d, 609.3).
//!
//! | `act` | Ops | CR |
//! |---|---|---|
//! | `Move(d)` | `CHOOSE_OBJ rS, #f, seat`; `MOVE_SET sS, #zone, #cause` (`dest::set_zone`) | 608.2d, 400.3 |
//! | `Destroy`, `DestroyNoRegen`, `Tap`, `Untap` | `CHOOSE_OBJ rS, #f, seat`; `BATCH_OPEN`; `FOR_EACH_IN rO, sS, #end`; the op on `rO`; `NEXT`; `BATCH_CLOSE` | 608.2d, 701.8a, 701.26 |
//!
//! The seat operand is the chooser's seat, with `n << 8` above it when `n` is
//! more than one: one pick list for all `n` (CR 609.3: fewer candidates, all of
//! them). Refusals: `engine:choose act in a mana ability`, `... in a batch`
//! (a suspension would split it, D4) and `engine:choose act set`.

use super::{Compiled, Text, dest, filter_ref_regs, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::{ChooseAct, ChooseActKind};
use gx_ir::filter::{ObjSet, Zone};

/// Compiles `Effect::ChooseAct(x)` into `t`.
pub(super) fn line(x: &ChooseAct, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:choose act in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose act in a batch".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = &x.set
    else {
        return Err("engine:choose act set".into());
    };
    let moved = match x.act {
        ChooseActKind::Move(d) => {
            let zc = dest::set_zone(d)?;
            if matches!(
                d,
                gx_ir::effect::Destination::LibraryTop | gx_ir::effect::Destination::LibraryBottom
            ) {
                c.library = true;
            }
            Some(zc)
        }
        _ => None,
    };
    let set_reg = sacrifice::free_set(t, "choose act")?;
    let mark = t.next;
    let f = filter_ref_regs(c, filter, t)?;
    let seat = player(&x.player, t)?;
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"): the
    // ability's controller chooses, whoever the chooser is.
    let seat = if crate::toggle::on("chooser-is-controller") {
        "ctx.controller".to_string()
    } else {
        seat
    };
    let n = if crate::toggle::on("choose-act-moves-all") {
        u8::MAX >> 1
    } else {
        x.n
    };
    let word = if n > 1 {
        let k = t.reg()?;
        t.lines
            .push(format!("ADD r{k}, {seat}, #{}", u32::from(n) << 8));
        format!("r{k}")
    } else {
        seat
    };
    t.lines.push(format!("CHOOSE_OBJ r{set_reg}, {f}, {word}"));
    t.next = mark;
    if let Some((zone, cause)) = moved {
        t.lines
            .push(format!("MOVE_SET s{set_reg}, #{zone}, #{cause}"));
        return Ok(());
    }
    let op = match x.act {
        ChooseActKind::Destroy => "DESTROY",
        ChooseActKind::DestroyNoRegen => "DESTROY_NO_REGEN",
        ChooseActKind::Tap => "TAP",
        _ => "UNTAP",
    };
    let o = t.reg()?;
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("{op} r{o}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{set_reg}, #{end}");
    }
    t.next = mark;
    Ok(())
}
