//! `gx-compile::routine::delayed_trigger`: a delayed triggered ability made as
//! the routine resolves (CR 603.7a, 603.7b, 603.7c).
//!
//! The trigger's event and body compile as one of the card's trigger rows that
//! is not printed (`layout::granted`), and the routine's effect table names it
//! by a `GrantTrigger` part ([`crate::effects::table_with`]), numbered with the
//! routine's `ADD_EFFECT` parts. The routine writes:
//!
//! | Trigger | Ops |
//! |---|---|
//! | its event names target `i` ("when that creature dies") | `LINK rSrc, #LINK`, then `DELAY #part, #PROGRAM, #key` with `NAMED` |
//! | its body holds `Created(_)` or `Moved(k)` | `DELAY #part, #PROGRAM, #(key \| held(reg))` over the existing set register |
//! | its body holds `One(Target(i))` | `SET_OP sR, sR, #0`; `SET_ADD sR, rSrc, #0`; `DELAY #part, #PROGRAM, #(key \| held(R))` |
//! | its body holds `One(TargetBecame(i))` or `One(EventDestination)` | the same, over the register the move left (`FOLLOW` for the event's new object) |
//! | any other | `DELAY #part, #PROGRAM, #key` |
//!
//! The key (`gx_prog::delayed`) sets `THIS_TURN` when `!d.next`, `NAMED` when
//! `d.subject.is_some()`, `HELD` when `d.hold.is_some()`, and `ONCE` when
//! `d.once`. An illegal target writes no link (or an empty held set), so the
//! delayed trigger cannot affect it (CR 608.2b).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::ability::{DelayedTrigger, TriggerEvent};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_prog::delayed;

/// Whether `ev` is a regular event a delayed record can watch (CR 603.7):
/// state triggers, Saga chapters, Class levels, mana triggers, per-turn
/// wrappers and unbuilt layout triggers are refused.
fn supported_event(ev: &TriggerEvent) -> bool {
    match ev {
        TriggerEvent::Batch(inner) => supported_event(inner),
        TriggerEvent::State(_)
        | TriggerEvent::StateCount(..)
        | TriggerEvent::Chapter(_)
        | TriggerEvent::ClassLevel { .. }
        | TriggerEvent::TappedForMana { .. }
        | TriggerEvent::OnceEachTurn(_)
        | TriggerEvent::NthEachTurn(..)
        // CR 506.5: the declaration's alone test is a printed row's; no
        // delayed record carries it, so a delayed one stays refused.
        | TriggerEvent::AttacksAlone(_)
        | TriggerEvent::UnlocksThisDoor
        | TriggerEvent::FullyUnlocks(_)
        | TriggerEvent::Mutates(_) => false,
        _ => true,
    }
}

/// Compiles the creation of delayed trigger `d` into `t`.
pub(super) fn line(d: &DelayedTrigger, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !supported_event(&d.event) || (d.next && !d.once) {
        return Err("engine:delayed trigger next occurrence".into());
    }
    if d.subject.is_some() && d.hold.is_some() {
        return Err("engine:held set".into());
    }
    let held_reg = match &d.hold {
        None => None,
        Some(ObjSet::Created(_)) => {
            super::created::ready(t)?;
            Some(0)
        }
        Some(ObjSet::Moved(k)) => Some(super::sacrifice::moved_reg(*k, t)?),
        Some(ObjSet::One(ObjRef::Target(i))) => {
            if t.batched {
                return Err("engine:held set".into());
            }
            c.targets = c.targets.max(*i + 1);
            let reg = super::sacrifice::free_set(t, "delay")?;
            let src = t.copy(*i);
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            t.lines.push(format!("SET_ADD s{reg}, r{src}, #0"));
            Some(reg)
        }
        // CR 603.7c, 400.7: the object a move of target `i` made, or the new
        // object the trigger's event subject became, read as this ability
        // resolves (not a later object of the same card).
        Some(ObjSet::One(o @ (ObjRef::TargetBecame(_) | ObjRef::EventDestination))) => {
            if t.batched {
                return Err("engine:held set".into());
            }
            if let ObjRef::TargetBecame(i) = o {
                c.targets = c.targets.max(*i + 1);
            }
            let reg = super::sacrifice::free_set(t, "delay")?;
            let src = super::guards::resolve_obj(*o, t)?;
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            t.lines.push(format!("SET_ADD s{reg}, {src}, #0"));
            Some(reg)
        }
        Some(_) => return Err("engine:held set".into()),
    };
    let part = crate::effects::next_part(t)?;
    if let Some(i) = d.subject {
        c.targets = c.targets.max(i + 1);
        let src = t.copy(i);
        t.lines.push(format!("LINK r{src}, #{}", delayed::LINK));
    }
    let once = d.once && !crate::toggle::on("delayed-fires-every-time");
    let mut key = delayed::key(!d.next, d.subject.is_some(), once);
    if let Some(reg) = held_reg {
        key |= delayed::held(reg);
    }
    t.lines
        .push(format!("DELAY #{part}, #{}, #{key}", delayed::PROGRAM));
    Ok(())
}
