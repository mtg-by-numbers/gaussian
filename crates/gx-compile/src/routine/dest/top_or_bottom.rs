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
//! read is dead and nothing is posed (CR 608.2b). One object only: a set, a
//! move inside a simultaneous batch, and any other reference refuse by name.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use crate::routine::flow::{fill, hole};
use crate::routine::{Compiled, Text, player};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};

/// The refusal of every shape but one target outside a batch.
const SHAPE: &str = "engine:top or bottom of a set";

/// Compiles `Move(s, LibraryTopOrBottom)`.
pub(super) fn line(
    s: &ObjSet,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let ObjSet::One(o @ ObjRef::Target(i)) = s else {
        return Err(SHAPE.into());
    };
    if alone {
        return Err(SHAPE.into());
    }
    c.library = true;
    let mark = t.next;
    // Wrong compile (scenario mutant): the controller decides.
    let seat = if crate::toggle::on("top-or-bottom-controller-decides") {
        "ctx.controller".into()
    } else {
        player(&PlayerRef::OwnerOf(*o), t)?
    };
    let d = t.reg()?;
    t.lines.push(format!(
        "CHOOSE_VALUE r{d}, #{}, {seat}",
        gx_prog::op::OPTION_BASE + 2
    ));
    let to_bottom = hole(t);
    arms(*i, d, to_bottom, mark, c, t)
}

/// The two moves, the jump to the second filled in.
fn arms(
    i: u8,
    d: u8,
    to_bottom: usize,
    mark: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    t.lines.push(format!("MOVE r{i}, #0, #0"));
    let skip = hole(t);
    let bottom = t.pc();
    t.lines.push(format!("MOVE r{i}, #256, #0"));
    let end = t.pc();
    fill(t, to_bottom, format!("JUMP_IF r{d}, #{bottom}"));
    fill(t, skip, format!("JUMP #{end}"));
    t.release(mark, c);
    Ok(())
}
