//! `gx-compile::routine::targets::seam`: the target reads of the seam
//! effects (seams M1T-IR, SK-CHOOSE, M1-IR2, M1P): what each names, though a
//! lane may still refuse it in compile. Moved out of `targets.rs` whole.

use super::{Seen, filter, obj_ref, obj_set, player_ref, player_set, value};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet};

/// CR 610.3a: the returning objects and the object whose leaving returns them.
pub(super) fn return_after(objects: &ObjSet, until: ObjRef, seen: &mut Seen) {
    obj_set(objects, seen);
    obj_ref(until, seen);
}

/// The planned effects (seams M1T-IR, SK-CHOOSE) that read players or sets,
/// and a delayed trigger's followed target.
pub(super) fn planned(e: &Effect, seen: &mut Seen) {
    match e {
        Effect::SacrificeAny { players, set } => {
            player_set(players, seen);
            obj_set(set, seen);
        }
        Effect::PutFromHand { filter: f, .. } => filter(f, seen),
        Effect::ChooseMove { player, set, .. } => {
            player_ref(*player, seen);
            obj_set(set, seen);
        }
        // CR 603.7c: the target a delayed trigger's event follows; its body is
        // its own routine's (`routine::delayed_trigger`).
        Effect::DelayedTrigger(d) => {
            if let Some(i) = d.subject {
                obj_ref(ObjRef::Target(i), seen);
            }
        }
        _ => {}
    }
}

/// The reads of an M1P seam effect (M1P-0b): what each names, though its
/// lane refuses it in compile until it lands.
pub(super) fn m1p_effect(e: &Effect, seen: &mut Seen) {
    match e {
        Effect::Fight { a, b } => {
            obj_ref(*a, seen);
            obj_ref(*b, seen);
        }
        Effect::PutAttacking { from } => filter(from, seen),
        Effect::DieExileThisTurn(s)
        | Effect::ReturnAtNextEndStep { set: s, .. }
        | Effect::SkipNextUntap(s) => {
            obj_set(s, seen);
        }
        Effect::PreventToObject(x) => obj_set(&x.set, seen),
        // M1P-6: the copied object, its creator and the count (CR 707.2).
        Effect::CreateTokenCopies(k) => {
            obj_ref(k.of, seen);
            player_ref(k.who, seen);
            value(&k.count, seen);
        }
        _ => {}
    }
}
