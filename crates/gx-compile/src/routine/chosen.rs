//! `gx-compile::routine::chosen`: an instruction over up to `n` permanents
//! its player chooses as it runs (`ObjSet::ChosenUpTo`, CR 608.2d, 609.3).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Untap(ChosenUpTo { player: You, set: battlefield Zone, n })` | `ADD rK, ctx.controller, #(n << 8)`; `CHOOSE_OBJS rM, #f, rK`; `BATCH_OPEN`; `FOR_EACH_IN rO, s0, #end`; `UNTAP rO`; `NEXT #head`; `BATCH_CLOSE` | 608.2d, 609.3, 701.26b |
//!
//! `CHOOSE_OBJS` with a count word above the seat byte (gx-core
//! `exec::choice::objs`) asks the chooser for up to `n` battlefield permanents
//! that pass the set's filter, whoever controls them ("untap up to four
//! lands" may untap another player's land), and puts the picks in `s0`. The
//! chosen permanents untap together, one batch.
//!
//! Refusals: `engine:chosen up to in a mana ability`, `engine:chosen up to in
//! a batch` (a suspension would split the batch, D4), `engine:chosen up to
//! beside a set register` (the op always fills `s0`, so an earlier line that
//! names it refuses), `engine:chosen up to set` (not a plain battlefield set),
//! `compile:chosen up to player` (a chooser other than the controller).

use super::{Compiled, Text, filter_ref_regs, guards, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::filter::{ChosenUpTo, Filter, ObjSet, PlayerRef, Relation, Zone};

/// Conjoins `Filter::Tapped` onto `filter` unless already present
/// (CR 701.26b, 608.2d: only tapped permanents can be untapped).
fn with_tapped(filter: Filter) -> Filter {
    match filter {
        Filter::Tapped => Filter::Tapped,
        Filter::AllOf(v) if v.contains(&Filter::Tapped) => Filter::AllOf(v),
        Filter::AllOf(mut v) => {
            v.push(Filter::Tapped);
            Filter::AllOf(v)
        }
        other => Filter::AllOf(vec![other, Filter::Tapped]),
    }
}

/// Compiles `Untap(ChosenUpTo(x))` into `t` (CR 608.2d, 609.3, 701.26b).
pub(super) fn untap(x: &ChosenUpTo, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:chosen up to in a mana ability".into());
    }
    if t.batched {
        return Err("engine:chosen up to in a batch".into());
    }
    if x.player != PlayerRef::You {
        return Err("compile:chosen up to player".into());
    }
    if !matches!(
        x.set,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        }
    ) {
        return Err("engine:chosen up to set".into());
    }
    let zs = guards::set_filter_owner(&x.set)?;
    if !zs.excluded.is_empty() || !zs.guards.is_empty() || zs.owner.is_some() {
        return Err("engine:chosen up to set".into());
    }
    if sacrifice::free_set(t, "chosen up to")? != 0 {
        return Err("engine:chosen up to beside a set register".into());
    }
    // CR 701.26b, 608.2d: only tapped permanents can be untapped, so zero
    // tapped candidates resolve without posing a choice. Test-only wrong
    // compiles (docs/hld/16-scenarios.md, "Oracle faces"): offer untapped
    // permanents, only the chooser's own permanents, or one pick for any count.
    let base = if crate::toggle::on("chosen-up-to-offers-untapped") {
        zs.filter
    } else {
        with_tapped(zs.filter)
    };
    let filter = if crate::toggle::on("chosen-up-to-yours-only") {
        Filter::AllOf(vec![base, Filter::Controller(Relation::You)])
    } else {
        base
    };
    let n = if crate::toggle::on("chosen-up-to-one") {
        1
    } else {
        x.n
    };
    let f = filter_ref_regs(c, &filter, t)?;
    let seat = player(&x.player, t)?;
    let k = t.reg()?;
    let mask = t.reg()?;
    let o = t.reg()?;
    t.lines
        .push(format!("ADD r{k}, {seat}, #{}", u32::from(n) << 8));
    t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("UNTAP r{o}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s0, #{end}");
    }
    Ok(())
}
