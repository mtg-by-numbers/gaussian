//! `gx-compile::routine::delayed_trigger`: a delayed triggered ability made as
//! the routine resolves, lasting until end of turn (CR 603.7a, 603.7b).
//!
//! The trigger's event and body compile as one of the card's trigger rows that
//! is not printed (`layout::granted`), and the routine's effect table names it
//! by a `GrantTrigger` part ([`crate::effects::table_with`]), numbered with the
//! routine's `ADD_EFFECT` parts. The routine writes:
//!
//! | Trigger | Ops |
//! |---|---|
//! | its event names target `i` ("when that creature dies this turn") | `LINK ri, #LINK`, then `DELAY #part, #PROGRAM, #key` with the named bit |
//! | any other | `DELAY #part, #PROGRAM, #key` |
//!
//! The key (`gx_prog::delayed`) says "until end of turn" and, when the card
//! says so, "once". An illegal target writes no link, so no trigger is made
//! for it (CR 608.2b).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::ability::{DelayedTrigger, Step, TriggerEvent};
use gx_ir::filter::{ObjSet, PlayerSet};
use gx_prog::delayed;

/// Compiles the creation of delayed trigger `d` into `t`.
pub(super) fn line(d: &DelayedTrigger, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let held_created = match &d.hold {
        None => false,
        Some(ObjSet::Created(_)) if d.next && d.once && d.subject.is_none() => {
            super::created::ready(t)?;
            true
        }
        Some(_) => return Err("engine:held set".into()),
    };
    if d.next {
        let next_step = matches!(
            d.event,
            TriggerEvent::Step {
                step: Step::Upkeep | Step::End,
                players: PlayerSet::All,
            }
        );
        if !next_step || !d.once || d.subject.is_some() {
            return Err("engine:delayed trigger next occurrence".into());
        }
    }
    let part = crate::effects::next_part(t)?;
    if let Some(i) = d.subject {
        c.targets = c.targets.max(i + 1);
        t.lines.push(format!("LINK r{i}, #{}", delayed::LINK));
    }
    let once = d.once && !crate::toggle::on("delayed-fires-every-time");
    let mut key = delayed::key(!d.next, d.subject.is_some(), once);
    if held_created {
        key |= delayed::held(0);
    }
    t.lines
        .push(format!("DELAY #{part}, #{}, #{key}", delayed::PROGRAM));
    Ok(())
}
