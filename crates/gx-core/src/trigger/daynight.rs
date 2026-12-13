//! The trigger on the day and night designation changing (CR 732.1, 603.2).

use gx_state::event::EmitStore;
use gx_state::event::emit::face_change;

/// CR 732.1, 603.2: whether the `SetFace` `ev` turns day to night or night to
/// day: a change of the designation, from one of the two, not from neither.
pub(super) fn changed<G: EmitStore + ?Sized>(g: &mut G, ev: &gx_state::event::Event) -> bool {
    use face_change::day_night::NEITHER;
    let was = g.regions().header.day_night;
    // Engine point: the first day or night is heard as a change.
    let first = gx_state::mutant::on("day-night-hears-the-first");
    ev.cause == face_change::DAY_NIGHT && (was != NEITHER || first) && u32::from(was) != ev.c()
}
