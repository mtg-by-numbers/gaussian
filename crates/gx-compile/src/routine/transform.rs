//! Transform, convert and flip (CR 701.27a, 701.28a, 710.4, 712.7): each object of
//! the set gets one `SET_FACE <o>, <code>, #0`, code 0 transform, 1 convert, 2 flip
//! (`gx_state::event::emit::faces::face_change`). The executor applies CR
//! 701.27c-g, 701.28 and 712.12a: nothing happens to a card that is not
//! double-faced, is face down, or has transformed since the ability went on
//! the stack. Set forms `each_obj` cannot express by name refuse there.

use gx_ir::filter::ObjSet;

use super::{Compiled, Text, each_obj};
use crate::filter::Refusal;

/// `SET_FACE` face-change code for transform (CR 701.27a).
pub(in crate::routine) const TRANSFORM: u8 = 0;
/// `SET_FACE` face-change code for convert (CR 701.28a).
pub(in crate::routine) const CONVERT: u8 = 1;
/// `SET_FACE` face-change code for a flip (CR 710.4).
pub(in crate::routine) const FLIP: u8 = 2;

/// One `SET_FACE` of face-change `code` per object of `s`.
pub(super) fn line(
    s: &ObjSet,
    code: u8,
    alone: bool,
    t: &mut Text<'_>,
    c: &mut Compiled,
) -> Result<(), Refusal> {
    each_obj(s, alone, false, t, c, |o| {
        format!("SET_FACE {o}, #{code}, #0")
    })
}
