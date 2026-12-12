//! `gx-compile::routine::keyword_act`: `Effect::KeywordAct` (CR 701) as
//! routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `KeywordAct::Connive(o, Fixed(n))`, `o` the source or a target | `GET rW, o, #CONTROLLER`; `DRAW rW, #n`; `ADD rK, rW, #(n << 8)`; `CHOOSE_HAND rN, #any, rK`; `MOVE_SET sN, #GRAVEYARD, #DISCARD`; `LOAD rA, #0`; `FOR_EACH_IN rO, sN, #end`; `TEST rY, #nonland, rO`; `ADD rA, rA, rY`; `NEXT`; `JUMP_IF_NOT rA, #done`; `ADD_COUNTERS o, #PLUS_ONE, rA` | 701.50a, 701.50e |
//!
//! The permanent's controller draws, then discards, then the permanent gets a
//! +1/+1 counter for each nonland card of the set the discard collected (the
//! cards that reached the graveyard, not a graveyard's count before and
//! after). `GET` reads a permanent that has left the battlefield as it last
//! existed, so its last controller still draws and discards (CR 701.50c); the
//! counter on a gone object does nothing (CR 608.2b). An empty library or
//! hand still connives (CR 701.50b). A count that is not a constant of 1 to
//! 31, the event subject (several permanents connive at once, CR 701.50f) and
//! a body in a batch refuse by name.

use super::sacrifice::free_set;
use super::{Compiled, Text, counter::PLUS_ONE, filter_ref, guards::resolve_obj};
use crate::filter::Refusal;
use gx_ir::effect::KeywordAct;
use gx_ir::filter::{CardType, Filter, ObjRef, Zone};
use gx_ir::value::Value;
use gx_prog::filter::prop;

/// The most cards one `CHOOSE_HAND` picks (bits 8-12 of its seat word).
const PICK_MAX: i32 = 31;
/// `MOVE_SET`'s zone operand: the owner's graveyard.
const GRAVEYARD: u8 = 3;
/// `MOVE_SET`'s cause operand: `Cause::Discard` (`gx-state::zone`).
const DISCARD: u8 = 4;

/// Compiles `Effect::KeywordAct(a)` into `t`.
pub(super) fn line(a: &KeywordAct, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match a {
        KeywordAct::Connive(o, n) => connive(*o, n, c, t),
    }
}

/// The connive of the permanent `o` names, `n` times at once (CR 701.50a).
fn connive(o: ObjRef, n: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if o == ObjRef::EventSubject {
        return Err("engine:connive several".into());
    }
    let n = match n {
        Value::Fixed(n) if (1..=PICK_MAX).contains(n) => *n,
        _ => return Err("engine:connive count".into()),
    };
    if t.batched {
        return Err("engine:connive in a batch".into());
    }
    let on = o;
    let o = resolve_obj(o, t)?;
    c.library = true;
    let reg = free_set(t, "connive")?;
    let any = filter_ref(c, &Filter::Any, t.st)?;
    // Scoped wrong compile (CR 701.50a): lands count as well.
    let counted = if crate::toggle::on("connive-counts-lands") {
        Filter::Any
    } else {
        Filter::Not(Box::new(Filter::Type(CardType::Land)))
    };
    let counted = filter_ref(c, &counted, t.st)?;
    let (w, k, acc, card, yes) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    let mut gone = None;
    // Scoped wrong compile (CR 701.50c): a permanent gone from the battlefield
    // does not connive at all (the body runs for the permanent only while it
    // is there).
    if crate::toggle::on("connive-needs-permanent") {
        let live = Filter::AllOf(vec![
            Filter::Zone(Zone::Battlefield),
            Filter::SameObject(on),
        ]);
        let live = super::filter_ref_regs(c, &live, t)?;
        gone = Some((t.lines.len(), live.clone()));
        t.lines.push(format!("FOR_EACH_OBJ r{yes}, {live}, #0"));
    }
    t.lines
        .push(format!("GET r{w}, {o}, #{}", prop::CONTROLLER));
    t.lines.push(format!("DRAW r{w}, #{n}"));
    t.lines.push(format!("ADD r{k}, r{w}, #{}", n << 8));
    t.lines.push(format!("CHOOSE_HAND r{reg}, {any}, r{k}"));
    t.lines
        .push(format!("MOVE_SET s{reg}, #{GRAVEYARD}, #{DISCARD}"));
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{yes}, {counted}, r{card}"));
    t.lines.push(format!("ADD r{acc}, r{acc}, r{yes}"));
    t.lines.push(format!("NEXT #{head}"));
    let done = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{card}, s{reg}, #{done}");
    }
    t.lines.push(format!("JUMP_IF_NOT r{acc}, #{}", done + 2));
    t.lines
        .push(format!("ADD_COUNTERS {o}, #{PLUS_ONE}, r{acc}"));
    if let Some((at, live)) = gone {
        let end = t.pc();
        if let Some(l) = t.lines.get_mut(at) {
            *l = format!("FOR_EACH_OBJ r{yes}, {live}, #{end}");
        }
    }
    Ok(())
}
