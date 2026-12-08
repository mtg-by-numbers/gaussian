//! `gx-compile::routine::chosen`: an instruction over up to `n` (or any number
//! of) permanents its player chooses as it runs (`ObjSet::ChosenUpTo`,
//! CR 608.2d, 609.3).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Untap(ChosenUpTo { player: You, set: battlefield Zone, n })` | `ADD rK, ctx.controller, #(n << 8)`; `CHOOSE_OBJS rM, #f, rK`; `BATCH_OPEN`; `FOR_EACH_IN rO, s0, #end`; `UNTAP rO`; `NEXT #head`; `BATCH_CLOSE` | 608.2d, 609.3, 701.26b |
//! | `Tap(ChosenUpTo { .. })` | same with `TAP rO` | 608.2d, 609.3, 701.26a |
//! | `Destroy(ChosenUpTo { .. })` / `DestroyNoRegen` | same with `DESTROY rO` (or `MOVE_SET s0, #3, #1` when a later instruction reads `Moved`) | 608.2d, 701.8a, 608.2c |
//! | `Move(ChosenUpTo { .. }, dest)` | `CHOOSE_OBJS rM, #f, rK`; `MOVE_SET s0, #zone, #cause` (records `s0` for a later `Moved` read) | 608.2d, 400.3, 608.2c |
//!
//! `CHOOSE_OBJS` with a count word above the seat byte (gx-core
//! `exec::choice::objs`) asks the chooser for up to `n` battlefield permanents
//! (`n = 255` for any number) that pass the set's filter, whoever controls
//! them, and puts the picks in `s0`.
//!
//! Refusals: `engine:chosen up to in a mana ability`, `engine:chosen up to in
//! a batch` (a suspension would split the batch, D4), `engine:chosen up to
//! beside a set register` (the op always fills `s0`), `engine:chosen up to
//! set` (not a plain battlefield set), `engine:chosen up to count` (`0` or
//! reserved `254`), `compile:chosen up to player` (a chooser other than the
//! controller), `engine:chosen up to library order` (multiple cards to a
//! library without an owner order choice).

use super::{Compiled, Text, dest, filter_ref_regs, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::Destination;
use gx_ir::filter::{ChosenUpTo, Filter, ObjSet, PlayerRef, Relation, Zone};

/// Emits the `CHOOSE_OBJS` prefix for `x`, placing the picks in `s0`
/// (CR 608.2d, 609.3). Shared by [`untap`], [`tap`], [`destroy`], [`move_to`]
/// and `until::exile`.
pub(super) fn choose(x: &ChosenUpTo, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:chosen up to in a mana ability".into());
    }
    if t.batched {
        return Err("engine:chosen up to in a batch".into());
    }
    if x.player != PlayerRef::You {
        return Err("compile:chosen up to player".into());
    }
    // 254 (`0xFE`) is `mixed::SOURCE_WORD` in `gx-core::exec::choice::objs`.
    if x.n == 0 || x.n == 254 {
        return Err("engine:chosen up to count".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: raw,
    } = &x.set
    else {
        return Err("engine:chosen up to set".into());
    };
    if sacrifice::free_set(t, "chosen up to")? != 0 {
        return Err("engine:chosen up to beside a set register".into());
    }
    // Test-only wrong compiles (docs/hld/16-scenarios.md, "Oracle faces"):
    // only the chooser's own permanents, or one pick for any count.
    let filter = if crate::toggle::on("chosen-up-to-yours-only") {
        Filter::AllOf(vec![raw.clone(), Filter::Controller(Relation::You)])
    } else {
        raw.clone()
    };
    let n = if crate::toggle::on("chosen-up-to-one") || crate::toggle::on("chosen-move-one") {
        1
    } else {
        x.n
    };
    // CR 608.2d (`MayForced`): skip the resolution choice altogether.
    if crate::toggle::on("split-found-choice-skipped") {
        t.lines.push("SET_OP s0, s0, #0".into());
        return Ok(());
    }
    let f = filter_ref_regs(c, &filter, t)?;
    let seat = player(&x.player, t)?;
    let k = t.reg()?;
    let mask = t.reg()?;
    t.lines
        .push(format!("ADD r{k}, {seat}, #{}", u32::from(n) << 8));
    t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
    Ok(())
}

/// Runs `op` on each object in `s0` inside one batch.
fn batch_each(t: &mut Text<'_>, op: impl FnOnce(&str) -> String) -> Result<(), Refusal> {
    let o = t.reg()?;
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(op(&format!("r{o}")));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s0, #{end}");
    }
    Ok(())
}

/// Compiles `Untap(ChosenUpTo(x))` into `t` (CR 608.2d, 609.3, 701.26b).
pub(super) fn untap(x: &ChosenUpTo, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    choose(x, c, t)?;
    batch_each(t, |o| format!("UNTAP {o}"))
}

/// Compiles `Tap(ChosenUpTo(x))` into `t` (CR 608.2d, 609.3, 701.26a).
pub(super) fn tap(x: &ChosenUpTo, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    choose(x, c, t)?;
    batch_each(t, |o| format!("TAP {o}"))
}

/// Compiles `Destroy(ChosenUpTo(x))` or `DestroyNoRegen(ChosenUpTo(x))` into `t`
/// (CR 608.2d, 701.8a, 608.2c).
pub(super) fn destroy(
    x: &ChosenUpTo,
    no_regen: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    choose(x, c, t)?;
    if !no_regen && t.this_way.read() {
        t.lines.push("MOVE_SET s0, #3, #1".into());
        sacrifice::record_this_way_reg(t, 0);
        return Ok(());
    }
    if no_regen {
        batch_each(t, sacrifice::destroy_no_regen)
    } else {
        batch_each(t, |o| format!("DESTROY {o}"))
    }
}

/// Compiles `Move(ChosenUpTo(x), d)` into `t` (CR 608.2d, 400.3, 608.2c).
pub(super) fn move_to(
    x: &ChosenUpTo,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if matches!(d, Destination::LibraryTop | Destination::LibraryBottom) {
        if x.n != 1 {
            return Err("engine:chosen up to library order".into());
        }
        c.library = true;
    }
    let (zone, cause) = dest::set_zone(d)?;
    choose(x, c, t)?;
    t.lines.push(format!("MOVE_SET s0, #{zone}, #{cause}"));
    sacrifice::record_this_way_reg(t, 0);
    Ok(())
}
