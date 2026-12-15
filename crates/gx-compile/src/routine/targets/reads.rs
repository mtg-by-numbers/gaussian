//! `gx-compile::routine::targets::reads`: the reads of `MayBy` and `DamageFrom`,
//! moved unchanged out of `targets.rs` for its line cap.

use super::{Seen, effects, note_info, obj_ref, player_ref, recipient, value};
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{ObjRef, PlayerRef};
use gx_ir::value::Value;

/// `MayBy`'s reads: the deciding player, then the steps.
pub(super) fn may_by(who: PlayerRef, steps: &[Effect], seen: &mut Seen) {
    player_ref(who, seen);
    effects(steps, seen);
}

/// `DamageFrom`'s reads: its source (whose information a target source
/// keeps, CR 608.2h), recipient and amount.
pub(super) fn damage_from(source: ObjRef, to: &Recipient, amount: &Value, seen: &mut Seen) {
    obj_ref(source, seen);
    if let ObjRef::Target(i) = source {
        note_info(i, seen);
    }
    recipient(to, seen);
    value(amount, seen);
}
