//! Face marks of created token copies (CR 707.8a, 701.27h, 202.3b).

use gx_prog::copy::{SAME_FACES, SAME_FACES_BACK, SINGLE_FACED};
use gx_prog::filter;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d11_copy_faces::Patch;
use gx_view::ce::part::{Program, copy_val, layout};
use gx_view::chars;

fn single_mark(prog: &dyn Program, v: u32, cur_mark: u16) -> u16 {
    let needs = layout::double_faced(prog.layout(copy_val::card(v)))
        || matches!(cur_mark, SAME_FACES | SAME_FACES_BACK);
    if needs && cur_mark != SINGLE_FACED {
        SINGLE_FACED
    } else {
        0
    }
}

fn same_mark(back_up: bool, cur_mark: u16) -> u16 {
    let want = if back_up { SAME_FACES_BACK } else { SAME_FACES };
    if cur_mark == want { 0 } else { want }
}

/// The face mark for a token that is made a copy of the object with the characteristics `e`: one that is
/// there, or one that is gone by its last known information (CR 608.2h). A double-faced object that is a
/// copy gives a token with the copied values on both faces, and one with one face a token with one
/// (CR 707.8a); [`chars::copied`] says which it is.
pub(crate) fn face_mark(prog: &dyn Program, patches: &[Patch], e: &ChEntry) -> u16 {
    let cur_mark = chars::face_mark_of(patches, copy_val::patch(e.copy));
    let st = chars::status(e);
    if st >> filter::status::FACE_DOWN & 1 != 0 {
        return single_mark(prog, e.copy, cur_mark);
    }
    let back_up = st >> filter::status::TRANSFORMED & 1 != 0;
    match chars::copied(e) {
        // Engine point (CR 707.8a): wrong, the copy of a copy has the faces of the card that was copied.
        chars::COPIED_ONE_FACE | chars::COPIED_TWO_FACES
            if gx_state::mutant::on("departed-token-faces-forgotten") =>
        {
            0
        }
        chars::COPIED_TWO_FACES => same_mark(back_up, cur_mark),
        chars::COPIED_ONE_FACE => single_mark(prog, e.copy, cur_mark),
        // No copy effect: a token's own mark goes with its values, but for the face that is up.
        _ if matches!(cur_mark, SAME_FACES | SAME_FACES_BACK) => same_mark(back_up, cur_mark),
        _ => 0,
    }
}
