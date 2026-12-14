//! `gx-compile::routine::seam::owners`: each player gains control of the
//! permanents they own (CR 613.1b, 611.2c, 108.3).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::OwnersGainControl(f)` | `FOR_EACH_OBJ rO, #f, #end`; `GET r0, rO, #OWNER`; `GET rC, rO, #CONTROLLER`; `EQ rC, rC, r0`; `GET rE, rO, #CONTROL_ENDS`; `LT rC, rE, rC`; `JUMP_IF rC, #next`; `ADD_EFFECT #part, rO, #INDEFINITE`; `NEXT #head` | 613.1b, 611.2c, 108.3 |
//!
//! Each permanent passing `f` on the battlefield gets one indefinite layer-2
//! effect on that object alone, its controller the owner: the part reads the
//! seat from `r0` as the effect is made (`from_regs`, CR 611.2d), so the set
//! and each seat are fixed then. A permanent gets none only when its owner
//! controls it now and no control effect that can end reaches it (`rC` is 1
//! and `rE` 0): had one ended, an earlier holder would have it back, so the
//! lasting effect is made first; a long game's full board makes none. The
//! part is `crate::effects::table_with`'s entry for this instruction.
//!
//! Refusals: `engine:owners control registers` when the body has a target or
//! an earlier register (`r0` is the seat's), `compile:registers`.

use super::super::{Compiled, Text, filter_ref};
use crate::effects::{INDEFINITE, next_part};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, Zone};
use gx_prog::filter::prop;

/// Compiles `Effect::OwnersGainControl(f)` into `t`.
pub(in crate::routine) fn line(
    f: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.targets > 0 || t.next > 0 {
        return Err("engine:owners control registers".into());
    }
    let part = next_part(t)?;
    let f = Filter::AllOf(vec![f.clone(), Filter::Zone(Zone::Battlefield)]);
    let f = filter_ref(c, &f, t.st)?;
    // `r0` holds the seat the part reads; the others are scratch.
    let (seat, o, ctl, ends) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    let head = t.lines.len();
    t.lines.push(String::new());
    // Scoped wrong compile (CR 613.1b, 108.3): every permanent goes to the
    // seat that controls the ability's source, not to its own owner.
    if crate::toggle::on("owners-control-to-controller") {
        t.lines
            .push(format!("GET r{seat}, ctx.self, #{}", prop::CONTROLLER));
    } else {
        t.lines.push(format!("GET r{seat}, r{o}, #{}", prop::OWNER));
    }
    t.lines
        .push(format!("GET r{ctl}, r{o}, #{}", prop::CONTROLLER));
    t.lines.push(format!("EQ r{ctl}, r{ctl}, r{seat}"));
    // Scoped wrong compile (CR 613.1b, 611.2a): an ending control effect is
    // never read, so a permanent its owner holds by one is skipped.
    if !crate::toggle::on("owners-control-ends-unread") {
        t.lines
            .push(format!("GET r{ends}, r{o}, #{}", prop::CONTROL_ENDS));
        t.lines.push(format!("LT r{ctl}, r{ends}, r{ctl}"));
    }
    let skip = t.lines.len();
    t.lines.push(String::new());
    // Scoped wrong compile (CR 613.1b, 108.3): the effect is not made.
    if !crate::toggle::on("owners-control-not-made") {
        t.lines
            .push(format!("ADD_EFFECT #{part}, r{o}, #{INDEFINITE}"));
    }
    let next = t.lines.len();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    for (at, l) in [
        (head, format!("FOR_EACH_OBJ r{o}, {f}, #{end}")),
        (skip, format!("JUMP_IF r{ctl}, #{next}")),
    ] {
        if let Some(x) = t.lines.get_mut(at) {
            *x = l;
        }
    }
    Ok(())
}
