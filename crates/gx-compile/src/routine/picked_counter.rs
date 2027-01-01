//! `gx-compile::routine::counters_on::picked`: one counter of a kind the controller picks among
//! those on an object or player (`Effect::PickedCounter`, CR 122.1, 608.2d).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `PickedCounter { on, act }` | `CHOOSE_VALUE k, #(CHOICE_COUNTER + o), ctx.controller`, `o` the register of `on`, then one of the three below with `#(COUNTER_IN + k)` | 608.2d |
//! | `Another` | `ADD_COUNTERS o, #k, #1` | 122.1 |
//! | `Remove` | `REMOVE_COUNTERS o, #k, #1` | 122.1 |
//! | `Move(to)` | `MOVE_COUNTERS o, to, #(1 << 8 \| k)` | 122.5 |
//! | `Missing(to)` | `COUNT_COUNTERS n, to, #k`, `JUMP_IF n` past `ADD_COUNTERS to, #k, #1` | 122.1 |
//!
//! The engine asks only when two kinds or more are there; with none, or with the object gone,
//! `k` is 0 and the last op does nothing (`gx-core::exec::choice::counter_kind`).

use super::super::{Compiled, Refusal, Text, guards, value};
use gx_ir::effect::{CounterAct, CounterHolder, PickedCounter};
use gx_ir::filter::ObjRef;
use gx_prog::op::{CHOICE_COUNTER, COUNTER_IN};

/// Compiles `x` (module docs).
pub(super) fn line(x: &PickedCounter, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let on = match x.on {
        CounterHolder::Object(o) => guards::resolve_obj(o, t)?,
        CounterHolder::Player(p) => value::player(&p, t)?,
    };
    let o = match register(&on) {
        Some(o) => o,
        None => {
            let r = t.reg()?;
            t.lines.push(format!("LOAD r{r}, {on}"));
            r
        }
    };
    // An object that was to be found and was not is the 0 its register holds, which an op would
    // read as the first player (CR 609.3). A target or the source is never 0.
    let found = matches!(x.on, CounterHolder::Object(o) if !matches!(o, ObjRef::Source | ObjRef::Target(_)));
    let skip = found.then(|| {
        t.lines.push(String::new());
        t.lines.len() - 1
    });
    let k = t.reg()?;
    let kind = COUNTER_IN + u16::from(k);
    let choice = CHOICE_COUNTER + u16::from(o);
    t.lines
        .push(format!("CHOOSE_VALUE r{k}, #{choice}, ctx.controller"));
    let put = match x.act {
        CounterAct::Another => format!("ADD_COUNTERS r{o}, #{kind}, #1"),
        CounterAct::Remove => format!("REMOVE_COUNTERS r{o}, #{kind}, #1"),
        CounterAct::Move(ObjRef::Source) => {
            format!("MOVE_COUNTERS r{o}, ctx.self, #{}", 1 << 8 | kind)
        }
        CounterAct::Move(ObjRef::Target(i)) => {
            format!("MOVE_COUNTERS r{o}, r{i}, #{}", 1 << 8 | kind)
        }
        CounterAct::Missing(to) => {
            let to = guards::resolve_obj(to, t)?;
            let n = t.reg()?;
            t.lines.push(format!("COUNT_COUNTERS r{n}, {to}, #{kind}"));
            // Scoped wrong compile (CR 122.1): one that has the kind gets another.
            let after = t.pc()
                + if crate::toggle::on("missing-counter-put-anyway") {
                    1
                } else {
                    2
                };
            t.lines.push(format!("JUMP_IF r{n}, #{after}"));
            format!("ADD_COUNTERS {to}, #{kind}, #1")
        }
        CounterAct::Move(_) => return Err("engine:picked counter's new object".into()),
    };
    t.lines.push(put);
    let after = t.pc();
    if let Some(l) = skip.and_then(|at| t.lines.get_mut(at)) {
        *l = format!("JUMP_IF_NOT r{o}, #{after}");
    }
    c.regs = c.regs.max(t.next);
    Ok(())
}

/// The register an operand is, `None` for a context slot.
fn register(o: &str) -> Option<u8> {
    o.strip_prefix('r')?.parse().ok()
}
