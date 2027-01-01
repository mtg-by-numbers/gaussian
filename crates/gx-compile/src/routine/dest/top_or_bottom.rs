//! `gx-compile::routine::dest::top_or_bottom`: "its owner puts it on the top or
//! bottom of their library" (CR 401.4, 400.3, 608.2d).
//!
//! | IR | Text |
//! |---|---|
//! | `Move(One(Target(i)), LibraryTopOrBottom)` | `GET rS, <target>, #OWNER`; `CHOOSE_VALUE rD, #(OPTION_BASE + 2), rS`; `JUMP_IF rD, #bottom`; `MOVE <target>, #0, #0`; `JUMP #end`; `MOVE <target>, #256, #0` |
//!
//! The owner's seat is read before the move and the decision is posed to that
//! seat, never to the controller of a permanent someone else controls (CR
//! 108.3, 400.3). An illegal target leaves its register dead, so the owner
//! read is dead and nothing is posed (CR 608.2b). "Put it on your choice of the top or bottom" poses it to the
//! ability's controller instead (`LibraryTopOrBottomYours`), of a target or of the card the event's object became,
//! and nothing when that card is no longer there. One object only: a set, a move inside a simultaneous
//! batch, and any other reference refuse by name.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use crate::routine::flow::{fill, hole};
use crate::routine::guards::resolve_obj;
use crate::routine::{Compiled, Text, if_there, player};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};

/// The refusal of every shape but one object outside a batch.
const SHAPE: &str = "engine:top or bottom of a set";

/// Compiles `Move(s, LibraryTopOrBottom)`, or with `yours` the move of which the ability's controller decides.
pub(super) fn line(
    s: &ObjSet,
    (alone, yours): (bool, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let o = match s {
        ObjSet::One(o @ ObjRef::Target(_)) => *o,
        ObjSet::One(o @ (ObjRef::EventDestination | ObjRef::SourceBecame)) if yours => *o,
        _ => return Err(SHAPE.into()),
    };
    if alone {
        return Err(SHAPE.into());
    }
    c.library = true;
    let mark = t.next;
    // Wrong compiles (scenario mutants): the other of the two decides.
    let wrong = match yours {
        true => crate::toggle::on("top-or-bottom-owner-decides"),
        false => crate::toggle::on("top-or-bottom-controller-decides"),
    };
    let at = match o {
        ObjRef::Target(i) => format!("r{i}"),
        // The card the source became is found as a set of at most one (CR 400.7e).
        ObjRef::SourceBecame => {
            let set = crate::routine::follow::gathered(s, "top or bottom", c, t)?;
            let r = t.reg()?;
            t.lines.push(format!("LOAD r{r}, #0"));
            let next = t.pc() + 1;
            t.lines.push(format!("FOR_EACH_IN r{r}, s{set}, #{next}"));
            // Its register holds 0 when the card is gone: no question then, and no move (CR 608.2d).
            t.picked.push(r);
            format!("r{r}")
        }
        _ => resolve_obj(o, t)?,
    };
    if_there(&at, t, |t| {
        let seat = if yours != wrong {
            "ctx.controller".into()
        } else {
            player(&PlayerRef::OwnerOf(o), t)?
        };
        let d = t.reg()?;
        t.lines.push(format!(
            "CHOOSE_VALUE r{d}, #{}, {seat}",
            gx_prog::op::OPTION_BASE + 2
        ));
        let to_bottom = hole(t);
        arms(&at, d, to_bottom, t);
        Ok(())
    })?;
    if o == ObjRef::SourceBecame {
        t.picked.pop();
    }
    t.release(mark, c);
    Ok(())
}

/// The two moves, the jump to the second filled in.
fn arms(at: &str, d: u8, to_bottom: usize, t: &mut Text<'_>) {
    t.lines.push(format!("MOVE {at}, #0, #0"));
    let skip = hole(t);
    let bottom = t.pc();
    t.lines.push(format!("MOVE {at}, #256, #0"));
    let end = t.pc();
    fill(t, to_bottom, format!("JUMP_IF r{d}, #{bottom}"));
    fill(t, skip, format!("JUMP #{end}"));
}
