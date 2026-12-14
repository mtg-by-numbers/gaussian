//! The test of an unlock (CR 709.5c, 709.5f), for `SET_FACE` with the change
//! `UNLOCK`: it asks only the layout and the facts word.

use gx_state::facts::{self, DOOR_0, DOOR_1};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;

/// The object and door `want` (0 the left half, 1 the right) when that door of
/// slot `si`, a Room of layout `lay`, is locked.
pub(super) fn target(
    lay: u8,
    si: usize,
    s: &Slot,
    facts: &[u64],
    want: u8,
) -> Option<(ObjRef, u8)> {
    let door = match want {
        0 => DOOR_0,
        1 => DOOR_1,
        _ => return None,
    };
    let w = facts.get(si).copied().unwrap_or(0);
    (lay == gx_view::ce::part::layout::ROOM && facts::get(w, door) == 0).then_some((
        ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        },
        want,
    ))
}

/// CR 709.5b: the copiable value of a copy of `v`. A copy of a Room has both
/// halves whichever doors the Room has unlocked, and no door unlocked itself:
/// it names the shared type line (face 3). Anything but a Room is `v`.
#[inline]
pub(super) fn copy(prog: &dyn gx_view::derive::Program, v: u32) -> u32 {
    use gx_view::ce::part::copy_val;
    if !prog.has_rooms()
        || prog.layout(copy_val::card(v)) != gx_view::ce::part::layout::ROOM
        // Engine point (CR 709.5b): the copy keeps the doors the Room had.
        || gx_state::mutant::on("room-copy-keeps-doors")
    {
        return v;
    }
    copy_val::pack(copy_val::card(v), 3, copy_val::patch(v))
}
