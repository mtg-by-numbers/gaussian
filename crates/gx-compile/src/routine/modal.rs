//! `gx-compile::routine::modal`: a modal spell's modes (CR 700.2a) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Modal(modes)` | `MODE rM`, then for each mode m: `EQ rT, rM, #(1 << m)`, `JUMP_IF_NOT rT, #next`, the mode's effects, `JUMP #end` (the last mode has no jump) | 700.2a, 601.2b |
//!
//! `MODE` reads the mode word of the resolving spell, bit m set for the
//! chosen mode m, so a mode's test compares it with `1 << m`. A mode's
//! effects name the body's targets by their own (renumbered) indices, so
//! they read the target registers the `Resolve` frame loaded for the chosen
//! mode alone (CR 700.2c, 608.2b); the registers of the other modes' targets
//! hold nothing and no effect of those modes runs.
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
    let mut exits = Vec::new();
    for (m, (_, effects)) in x.modes.iter().enumerate() {
        t.lines.push(format!("EQ r{test}, r{word}, #{}", 1u32 << m));
        let skip = t.pc();
        t.lines.push(String::new());
        for e in effects {
            super::line(e, c, t)?;
        }
        if m + 1 < x.modes.len() {
            exits.push(t.pc());
            t.lines.push(String::new());
        }
        let next = t.pc();
        if let Some(l) = t.lines.get_mut(skip) {
            *l = format!("JUMP_IF_NOT r{test}, #{next}");
        }
    }
    let end = t.pc();
    for at in exits {
        if let Some(l) = t.lines.get_mut(at) {
            *l = format!("JUMP #{end}");
        }
    }
    Ok(())
}
