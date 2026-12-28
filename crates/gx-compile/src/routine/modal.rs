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
//! those modes runs. A mode compiles with a moved-set state of its own, its
//! effect `i` being the `i` a `Moved(i)` read in that mode names (CR 608.2c).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md) "Modes and their targets"; module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, arith::Performed, results::ThisWay};
use crate::filter::Refusal;
use gx_ir::effect::Body;
use gx_ir::modal::{MAX_MODES, Modal};

/// Compiles a modal spell's modes `x` into `t`.
pub(super) fn line(x: &Modal, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if x.modes.len() > MAX_MODES {
        return Err("engine:modes".into());
    }
    let word = t.reg()?;
    let mark = t.next;
    t.lines.push(format!("MODE r{word}"));
    for (m, (_, effects)) in x.modes.iter().enumerate() {
        // The test register lives from the bit test to the jump only: the mode's
        // own registers may start at it, and the next mode picks a free one again.
        let test = t.reg()?;
        if m > 0 {
            t.lines.push(format!("DIV r{word}, r{word}, #2"));
        }
        t.lines.push(format!("DIV r{test}, r{word}, #2"));
        t.lines.push(format!("MUL r{test}, r{test}, #2"));
        t.lines.push(format!("NE r{test}, r{word}, r{test}"));
        let skip = t.pc();
        t.lines.push(String::new());
        t.next = test;
        // CR 608.2c: a `Moved(i)` in a mode names the mode's own effect `i`,
        // so the mode compiles with a moved-set state of its own.
        let mode = Body {
            effects: effects.clone(),
            ..Body::default()
        };
        let new = ThisWay::new(&mode, t.this_way.is_apart());
        let outer = core::mem::replace(&mut t.this_way, new);
        let own = Performed::of_mode(&mode, &t.performed);
        let amounts = core::mem::replace(&mut t.performed, own);
        let objects = t.own_objects();
        let done = super::created::mode_lines(effects, c, t);
        (t.this_way, t.performed) = (outer, amounts);
        t.made_objects(objects);
        done?;
        t.release(mark, c);
        let next = t.pc();
        if let Some(l) = t.lines.get_mut(skip) {
            *l = format!("JUMP_IF_NOT r{test}, #{next}");
        }
    }
    Ok(())
}
