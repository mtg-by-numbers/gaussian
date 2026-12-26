//! `gx-compile::routine::entering`: an effect that says what the objects a put makes are, on them as
//! they enter (CR 611.2e, 614.12).
//!
//! | IR | Ops |
//! |---|---|
//! | a put onto the battlefield, then `Continuous`es over the `ObjSet::Entering` of it | `BATCH_OPEN`; for each object `PUT_ONTO_BATTLEFIELD r, ..` and one `ADD_EFFECT #part, r, #0` for each effect; `BATCH_CLOSE` |
//!
//! The put and the effects are one batch, so what replaces or watches the entry meets the objects
//! as they are said to be. Each object has a record of its own: a move that something replaces
//! leaves a record of an object that never was, which the engine does not make. An effect over
//! `ObjSet::Created` ("becomes", "gains") stays an instruction after the put.
//!
//! Design: [05-ops-and-programs.md](../../../../docs/hld/05-ops-and-programs.md).

use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet};
use gx_ir::flow::Cond;

use super::Text;
use crate::filter::Refusal;

/// High-byte marker on `ADD_EFFECT`'s `INDEFINITE` duration operand: apply the entering effect
/// only if the entering permanent is a creature as it enters (CR 608.2c, 611.2e, 614.12).
pub(crate) const IF_CREATURE: u16 = 1 << 8;

/// The effect of `e` when it is over the objects a put makes as they enter, and whether it applies
/// only when the entering permanent is a creature (CR 608.2c, 611.2e, 614.12).
fn over(e: &Effect) -> Option<(&Continuous, bool)> {
    match e {
        Effect::Continuous(x) if matches!(x.on, Recipient::Objects(ObjSet::Entering(_))) => {
            Some((x, false))
        }
        Effect::If {
            cond:
                Cond::Is(
                    ObjRef::Returned(_) | ObjRef::TargetBecame(_),
                    Filter::Type(CardType::Creature),
                ),
            then,
            otherwise,
        } if otherwise.is_empty() => match then.as_slice() {
            [Effect::Continuous(x)] if matches!(x.on, Recipient::Objects(ObjSet::Entering(_))) => {
                Some((x, true))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether effect `i` of `list` is on what an earlier one makes as it enters: compiled with that one.
pub(super) fn follows(list: &[Effect], i: usize) -> bool {
    i > 0 && list.get(i).and_then(over).is_some()
}

/// Leaves the effects on what effect `i` of `list` makes for the put that is compiled next.
pub(super) fn leave(list: &[Effect], i: usize, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mut on = list.iter().skip(i + 1).map_while(over).peekable();
    if on.peek().is_none() {
        return Ok(());
    }
    let first = crate::effects::next_part(t)?;
    for (k, (x, if_creature)) in on.enumerate() {
        let part = first + k * crate::effects::SLOT;
        if part >= crate::effects::MAX_EFFECTS * crate::effects::SLOT {
            return Err("engine:effect count".into());
        }
        if x.duration != Duration::Indefinite || crate::effects::loads(x)? {
            return Err("engine:entering effect registers".into());
        }
        t.entering.push((part, if_creature));
    }
    Ok(())
}

/// The effects [`leave`] left, for the put that carries them.
pub(super) fn take(t: &mut Text<'_>) -> Vec<(usize, bool)> {
    core::mem::take(&mut t.entering)
}

/// Puts the effects `enter` on the object the put before left in `o`.
pub(super) fn with(enter: &[(usize, bool)], o: &str, lines: &mut Vec<String>) {
    if crate::toggle::on("created-effect-skipped") {
        return;
    }
    let dst = if crate::toggle::on("returned-object-is-the-old-one") {
        "ctx.self"
    } else {
        o
    };
    let ignore_cond = crate::toggle::on("entering-if-creature-ignored");
    lines.extend(enter.iter().map(|&(part, if_creature)| {
        let dur = if if_creature && !ignore_cond {
            crate::effects::INDEFINITE | IF_CREATURE
        } else {
            crate::effects::INDEFINITE
        };
        format!("ADD_EFFECT #{part}, {dst}, #{dur}")
    }));
}

/// Refuses when the instruction compiled after [`leave`] was no put that takes the effects.
pub(super) fn taken(t: &Text<'_>) -> Result<(), Refusal> {
    if t.entering.is_empty() {
        Ok(())
    } else {
        Err("compile:entering objects without their put".into())
    }
}
