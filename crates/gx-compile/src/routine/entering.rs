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
use gx_ir::filter::ObjSet;

use super::Text;
use crate::filter::Refusal;

/// The effect of `e` when it is over the objects a put makes as they enter.
fn over(e: &Effect) -> Option<&Continuous> {
    match e {
        Effect::Continuous(x) if matches!(x.on, Recipient::Objects(ObjSet::Entering(_))) => Some(x),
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
    for (k, x) in on.enumerate() {
        let part = first + k * crate::effects::SLOT;
        if part >= crate::effects::MAX_EFFECTS * crate::effects::SLOT {
            return Err("engine:effect count".into());
        }
        if x.duration != Duration::Indefinite || crate::effects::loads(x)? {
            return Err("engine:entering effect registers".into());
        }
        t.entering.push(part);
    }
    Ok(())
}

/// The effects [`leave`] left, for the put that carries them.
pub(super) fn take(t: &mut Text<'_>) -> Vec<usize> {
    core::mem::take(&mut t.entering)
}

/// Puts the effects `enter` on the object the put before left in `o`.
pub(super) fn with(enter: &[usize], o: &str, lines: &mut Vec<String>) {
    if crate::toggle::on("created-effect-skipped") {
        return;
    }
    let dst = if crate::toggle::on("returned-object-is-the-old-one") {
        "ctx.self"
    } else {
        o
    };
    lines.extend(
        enter
            .iter()
            .map(|part| format!("ADD_EFFECT #{part}, {dst}, #{}", crate::effects::INDEFINITE)),
    );
}

/// Refuses when the instruction compiled after [`leave`] was no put that takes the effects.
pub(super) fn taken(t: &Text<'_>) -> Result<(), Refusal> {
    if t.entering.is_empty() {
        Ok(())
    } else {
        Err("compile:entering objects without their put".into())
    }
}
