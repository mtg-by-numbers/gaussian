//! Effects on a Room's doors (CR 709.5f, 709.5g): each object of the set gets
//! one `SET_FACE <o>, <code>, #2`, code 5 unlocking a locked door and code 11
//! locking or unlocking one (`gx_state::event::emit::faces::face_change`), the
//! door operand 2 leaving the door to the controller. The executor asks only when
//! two doors fit, and an object that is not a Room on the battlefield is left
//! alone. A set is the Room picked just before; any other refuses.

use gx_ir::filter::ObjSet;

use super::{Compiled, Text, each_obj};
use crate::filter::Refusal;

/// `SET_FACE` change code that unlocks a locked door (CR 709.5f).
const UNLOCK: u8 = 5;
/// `SET_FACE` op-only change code that locks or unlocks a door (CR 709.5g).
const FLIP_DOOR: u8 = 11;

/// One `SET_FACE` per object of `s`: lock or unlock when `flip`, else unlock.
pub(super) fn line(
    s: &ObjSet,
    flip: bool,
    alone: bool,
    t: &mut Text<'_>,
    c: &mut Compiled,
) -> Result<(), Refusal> {
    let code = if flip { FLIP_DOOR } else { UNLOCK };
    // The one picked object of a kept set needs no batch, and the choice of its door could not wait in one.
    let picked = matches!(s, ObjSet::Moved(k) if super::pick::kept(*k));
    if !picked && !matches!(s, ObjSet::One(_) | ObjSet::EventGroup) {
        return Err("engine:doors of several".into());
    }
    each_obj(s, alone || picked, false, t, c, |o| {
        format!("SET_FACE {o}, #{code}, #2")
    })
}
