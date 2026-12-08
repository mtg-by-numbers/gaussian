//! `gx-compile::routine::modal`: a modal spell's modes (CR 700.2a) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Modal(modes)` | `MODE rM`, then for each mode m: (past the first) `DIV rM, rM, #2`; `DIV rT, rM, #2`, `MUL rT, rT, #2`, `NE rT, rM, rT` (bit m of the word), `JUMP_IF_NOT rT, #next`, the mode's effects | 700.2, 700.2a, 601.2b |
//!
//! `MODE` reads the mode word of the resolving spell, bit m set for each
//! chosen mode m. The op set has no bitwise `AND`, so `rM` is shifted right
//! once per mode and its low bit is tested: `rM` is odd when it differs
//! from twice its half. Every chosen mode runs, in printed order (CR 700.2a:
//! "choose two" and escalate spells; a "choose one" word has one bit, so the
//! others are skipped as before). A mode's effects name the body's targets
//! by their own (renumbered) indices, so they read the target registers the
//! `Resolve` frame loaded for the chosen modes alone (CR 700.2c, 608.2b);
//! the registers of the other modes' targets hold nothing and no effect of
//! those modes runs.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md) "Modes and their targets"; module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::modal::{MAX_MODES, Modal};

/// Compiles a modal spell's modes `x` into `t`.
pub(super) fn line(x: &Modal, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if x.modes.len() > MAX_MODES {
        return Err("engine:modes".into());
    }
    let word = t.reg()?;
    let test = t.reg()?;
    t.lines.push(format!("MODE r{word}"));
    for (m, (_, effects)) in x.modes.iter().enumerate() {
        if m > 0 {
            t.lines.push(format!("DIV r{word}, r{word}, #2"));
        }
        t.lines.push(format!("DIV r{test}, r{word}, #2"));
        t.lines.push(format!("MUL r{test}, r{test}, #2"));
        t.lines.push(format!("NE r{test}, r{word}, r{test}"));
        let skip = t.pc();
        t.lines.push(String::new());
        let saved = std::mem::replace(
            &mut t.this_way,
            super::sacrifice::ThisWay::for_effects(effects),
        );
        let res = (|| -> Result<(), Refusal> {
            for i in 0..effects.len() {
                t.this_way.at = i;
                if super::created::collects(effects, i) {
                    t.lines.push("COLLECT_NEXT s0".into());
                }
                super::reflexive::step(effects, i, c, t)?;
            }
            Ok(())
        })();
        t.this_way = saved;
        res?;
        let next = t.pc();
        if let Some(l) = t.lines.get_mut(skip) {
            *l = format!("JUMP_IF_NOT r{test}, #{next}");
        }
    }
    Ok(())
}
