//! `gx-compile::routine::targets::branch`: how the walk joins the bodies of a
//! conditional, a mode, a choice and a per-player run, moved unchanged out of
//! `targets.rs` for its line cap.

use super::{Seen, cond, effects, obj_set};
use gx_ir::each::ForEachObj;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjSet;
use gx_ir::flow::Cond;

/// A conditional's two bodies (CR 608.2c): a return in one branch does not
/// reach a read in the other, so both are read from the same entry state.
pub(super) fn branches(c: &Cond, then: &[Effect], otherwise: &[Effect], seen: &mut Seen) {
    cond(c, seen);
    let before = seen.returned;
    effects(then, seen);
    let after_then = seen.returned;
    seen.returned = before;
    effects(otherwise, seen);
    seen.returned |= after_then;
}

/// The modes of a choose-one spell (CR 700.2a): only one happens, so a return
/// in one mode does not reach a read in another; what follows sees them all.
pub(super) fn exclusive_modes(modes: &[(u8, Vec<Effect>)], seen: &mut Seen) {
    let (before, outer) = (seen.returned, seen.back.clone());
    let mut joined = before;
    for (_, v) in modes {
        seen.returned = before;
        effects(v, seen);
        joined |= seen.returned;
    }
    seen.returned = joined;
    // CR 700.2a: a `Moved(k)` in a mode names the mode's own effect `k`.
    seen.back = outer;
}

/// The two lists of a choose-one instruction (CR 608.2d): only one happens,
/// as with a modal spell's modes.
pub(super) fn exclusive_lists(lists: &[Vec<Effect>], seen: &mut Seen) {
    let before = seen.returned;
    let mut joined = before;
    for v in lists {
        seen.returned = before;
        effects(v, seen);
        joined |= seen.returned;
    }
    seen.returned = joined;
}

/// A body run once per player: walked twice when it returns or can move an object, so a
/// later player's pass sees what an earlier one returned.
pub(super) fn for_each_player(body: &[Effect], seen: &mut Seen) {
    let (before, met, still) = (seen.returned, seen.refs.len(), !seen.stirred);
    effects(body, seen);
    // A later pass also reads what an earlier one moved on (CR 608.2i).
    if seen.returned != before || (still && seen.stirred) {
        // The second pass meets the same references: each keeps one tag.
        seen.refs.truncate(met);
        effects(body, seen);
    }
}

/// A body run once per object of a set (`each_object`): the set's reads, then the body's. Over
/// what effect `k` moved, that move keeps each member's last-known image (CR 608.2h).
pub(super) fn for_each_object(x: &ForEachObj, seen: &mut Seen) {
    obj_set(&x.set, seen);
    if let ObjSet::Moved(k) | ObjSet::MovedWhere(k, _) = x.set {
        seen.this_way_lki |= 1u8.checked_shl(u32::from(k)).unwrap_or(0);
    }
    for_each_player(&x.body, seen);
}
