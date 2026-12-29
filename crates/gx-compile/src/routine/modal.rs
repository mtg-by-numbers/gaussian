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
//! With seven or eight targets there is no room for `rM` and `rT` over them. A mode that is one act on
//! its one target ([`only_target`]) is then told by the target's own register, `JUMP_IF_NOT r<k>, #next`:
//! the frame loads the targets of the chosen modes alone, so it holds 0 when the mode was not chosen.
//! `MODE` waits for the first mode that is told no such way, by when the registers of earlier ones are free.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md) "Modes and their targets"; module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, arith::Performed, results::ThisWay};
use crate::filter::Refusal;
use gx_ir::effect::{Body, Effect, Target, TargetKind};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::library::{Chosen, Library};
use gx_ir::modal::{MAX_MODES, Modal};
use gx_ir::value::Value;

/// Compiles a modal spell's modes `x` into `t`.
pub(super) fn line(x: &Modal, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if x.modes.len() > MAX_MODES {
        return Err("engine:modes".into());
    }
    // The mode word's register and the mode whose bit is its lowest, once a mode has read it. Where
    // the targets leave no room for it and the test, a mode told by its target does not ask for it.
    let tight = t.targets.len() + 2 > usize::from(gx_prog::op::REGS);
    let (mut word, mut mark) = (None, t.next);
    for (m, (start, effects)) in x.modes.iter().enumerate() {
        let own = (tight && word.is_none())
            .then(|| only_target(*start, effects, t.targets))
            .flatten();
        let test = if let Some(k) = own {
            // Wrong compile (CR 700.2c): the target of the mode beside it says whether it was chosen.
            k ^ u8::from(crate::toggle::on("mode-told-by-another-target"))
        } else {
            let (r, low) = match word {
                Some(w) => w,
                None => {
                    let r = t.reg()?;
                    mark = t.next;
                    t.lines.push(format!("MODE r{r}"));
                    (r, 0)
                }
            };
            word = Some((r, m));
            // The test register lives from the bit test to the jump only: the mode's
            // own registers may start at it, and the next mode picks a free one again.
            let test = t.reg()?;
            if m > low {
                t.lines
                    .push(format!("DIV r{r}, r{r}, #{}", 1u32 << (m - low)));
            }
            t.lines.push(format!("DIV r{test}, r{r}, #2"));
            t.lines.push(format!("MUL r{test}, r{test}, #2"));
            t.lines.push(format!("NE r{test}, r{r}, r{test}"));
            t.next = test;
            test
        };
        let skip = t.pc();
        t.lines.push(String::new());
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

/// The one target of a mode that starts at target `start` and is one act on that object. An act on a
/// target that has become illegal does nothing, whether its mode was chosen or not (CR 608.2b).
fn only_target(start: u8, effects: &[Effect], targets: &[Target]) -> Option<u8> {
    let one = |s: &ObjSet| matches!(s, ObjSet::One(ObjRef::Target(k)) if *k == start);
    let act = match effects {
        [Effect::Destroy(s) | Effect::Counter(s, _) | Effect::Move(s, _)] => one(s),
        [
            Effect::AddCounters {
                on,
                count: Value::Fixed(_),
                ..
            },
        ] => one(on),
        [Effect::Library(l)] => matches!(&**l, Library::Put { from: Chosen::Set(s), .. } if one(s)),
        _ => false,
    };
    let object = matches!(targets.get(usize::from(start))?.kind, TargetKind::Object(_));
    (act && object).then_some(start)
}
