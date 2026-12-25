//! `gx-compile::routine::targets::reads`: the reads of `MayBy` and `DamageFrom`,
//! moved unchanged out of `targets.rs` for its line cap.

use super::{Seen, effects, note_info, obj_ref, player_ref, recipient, value};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, PlayerRef};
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

/// Records `Cond::Is(ObjRef::Paid(k), f)` in `seen` (CR 400.7j, 608.2h).
pub(super) fn note_paid_cond(k: u8, f: &Filter, seen: &mut Seen) {
    if k >= 8 {
        seen.paid_other = true;
        return;
    }
    match &mut seen.paid_cond {
        Some((pk, _)) if *pk != k => seen.paid_other = true,
        Some((_, fs)) if fs.contains(f) => {}
        Some((_, fs)) => fs.push(f.clone()),
        None => seen.paid_cond = Some((k, vec![f.clone()])),
    }
}

/// The cost part and the filters of the tests `Cond::Is(ObjRef::Paid(k), f)`
/// makes of a paid object before it moves, each filter once in the order read
/// (CR 400.7j, 608.2h).
pub(crate) fn paid_cond(b: &Body) -> Option<(u8, Vec<Filter>)> {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.paid_cond
}
