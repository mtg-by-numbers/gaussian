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

/// The planned effects (seams M1T-IR, SK-CHOOSE, M1-IR2), fights and
/// sacrifices: the players, sets and objects they read, and a delayed
/// trigger's followed target.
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
        // CR 601.3: the card the permission allows to be cast; the cast
        // itself reads its own characteristics.
        Effect::MayCastThisTurn(o) => obj_ref(*o, seen),
        // CR 615.1: the sources whose damage the shield prevents.
        Effect::CreateShield(x) => filter(&x.sources, seen),
        // CR 610.3a (M1S-11, seam M1-IR2).
        Effect::ReturnAfter { objects, until } => return_after(objects, *until, seen),
        Effect::BecomeMonarch(p) => player_ref(*p, seen),
        Effect::FightEach { fighters, others } => {
            obj_set(fighters, seen);
            obj_set(others, seen);
        }
        Effect::Sacrifice { players, set, .. } | Effect::SacrificeN { players, set, .. } => {
            player_set(players, seen);
            obj_set(set, seen);
        }
        // SB-CHOOSE-CARDS: the chooser and the cards chosen among.
        Effect::ChooseCards(x) => {
            player_ref(x.player, seen);
            obj_set(&x.set, seen);
        }
        // CR 118.9: the linked card is not a target of this instruction; CR
        // 603.12: a reflexive trigger's body is its own routine's; CR
        // 701.34a, 104.3e, 700.2b: these read no target.
        _ => {}
    }
}

/// The reads of an M1P seam effect (M1P-0b): what each names, though its
/// lane refuses it in compile until it lands.
pub(super) fn m1p_effect(e: &Effect, seen: &mut Seen) {
    match e {
        // CR 701.3a: the attached object and its new host.
        Effect::Fight { a, b } | Effect::Attach { what: a, to: b } => {
            obj_ref(*a, seen);
            obj_ref(*b, seen);
        }
        Effect::PutAttacking { from } => filter(from, seen),
        Effect::DieExileThisTurn(s)
        | Effect::ReturnAtNextEndStep { set: s, .. }
        | Effect::SkipNextUntap(s)
        | Effect::BecomeRenowned(s) => {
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
