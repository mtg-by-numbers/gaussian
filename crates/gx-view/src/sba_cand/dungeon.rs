//! The dungeon completion check (CR 704.5t, 309.6): a dungeon in the command
//! zone whose owner's venture marker is on its bottom room.
//!
//! Every path here starts at a command-zone slot, so a game with no dungeon
//! pays one zone compare per slot it re-tests.

use super::{Facts, Layout, Program, obj, put_bit, ty};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

/// `1 << obj::DUNGEON_DONE` when command-zone slot `s` is a dungeon whose
/// owner's marker names it and rests on its bottom room (CR 309.6).
pub(super) fn bit(f: &Facts<'_>, prog: &dyn Program, s: &Slot) -> u32 {
    if prog.face(s.card, s.face).types & ty::DUNGEON == 0 {
        return 0;
    }
    let Some(m) = f.seat_facts.get(usize::from(s.owner())) else {
        return 0;
    };
    let held = usize::from(m.dungeon).checked_sub(1) == Some(usize::from(s.card));
    let done = prog
        .dungeons()
        .iter()
        .find(|d| d.card == s.card)
        .is_some_and(|d| d.bottom(m.room));
    u32::from(held && done) << obj::DUNGEON_DONE
}

/// Re-tests every command-zone dungeon after a seat's facts changed: the
/// marker moves with no change to the dungeon's own slot. Returns the slots
/// re-tested.
pub(super) fn retest(
    f: &Facts<'_>,
    sc: &mut [u8],
    lay: Layout,
    prog: &dyn Program,
    live: &mut u32,
) -> u32 {
    if prog.dungeons().is_empty() {
        return 0;
    }
    let mut tested = 0;
    for &si in zone::segment(f.order, f.zones, f.index, zone::command(f.n)) {
        let si = usize::from(si);
        let Some(s) = f.slots.get(si) else { continue };
        let b = bit(f, prog, s);
        if let Some(set) = sc.get_mut(lay.obj(obj::DUNGEON_DONE)..lay.obj(obj::DUNGEON_DONE + 1)) {
            put_bit(set, si, b != 0);
        }
        *live |= b;
        tested += 1;
    }
    tested
}
