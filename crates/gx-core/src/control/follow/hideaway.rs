//! `gx-core::control::follow::hideaway`: who may look at the cards a permanent
//! with hideaway exiled, once it changes hands (CR 702.75a, 406.3).
//!
//! A face-down permanent itself is shown to its new controller too (CR 708.5).
//!
//! The player who controls the permanent may look, so a new controller is shown
//! each card still face down in exile and linked to it. A card shown stays
//! known to that player while it is the same object (CR 406.3).
//!
//! Cost: one scan of the program's triggers for a permanent that changes hands,
//! and one of the links pool when it has hideaway.

use gx_prog::op::{Instr, Opcode};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::{self, ObjRef};
use gx_state::zone::status;
use gx_view::ce::part::{Program, copy_val};
use gx_view::derive::{Buffer, View};

use super::{Ctx, GameStore, StepError};

/// Whether a triggered ability of face `face` of `card` exiles with hideaway.
/// An activated ability that hides one card uses the same op and is not
/// hideaway: only who activated it looked.
fn has_hideaway(prog: &dyn Program, card: u16, face: u8) -> bool {
    (0..=u8::MAX)
        .map_while(|i| prog.trigger(card, face, i))
        .any(|t| {
            t.effect
                .ops
                .iter()
                .any(|&w| Instr::decode(w).is_ok_and(|i| i.op == Opcode::Hideaway))
        })
}

/// Whether the permanent in slot `si` hides cards with hideaway: the card it
/// is, or the one it is a copy of.
pub(crate) fn hides(prog: &dyn Program, slot: &Slot, view: &View<'_>, si: usize) -> bool {
    let copied = gx_view::chars::get(view, si)
        .filter(|e| copy_val::face(e.copy) & copy_val::PROFILE == 0)
        .map(|e| (copy_val::card(e.copy), copy_val::face(e.copy)));
    // Engine point (CR 702.75a): wrong, only who exiled the card may look.
    if gx_state::mutant::on("hideaway-new-controller-blind") {
        return false;
    }
    [Some((slot.card, slot.face)), copied]
        .into_iter()
        .flatten()
        .any(|(c, f)| has_hideaway(prog, c, f))
}

/// Lets `seat`, the new controller of `obj`, look at `obj` if it is face down (CR 708.5) and at
/// the cards `obj` hid.
pub(super) fn new_controller_looks<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
    seat: u8,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let Some(si) = store::resolve(r.slots, ObjRef::from_u32(obj)).map(usize::from) else {
        return Ok(());
    };
    let down = |s: &Slot| s.status & status::FACE_DOWN != 0;
    // Engine point (CR 708.5): wrong, a new controller may not look at a face-down permanent.
    if r.slots.get(si).is_some_and(down) && !gx_state::mutant::on("face-down-taken-unseen") {
        let ev = Event::new(K::LookAt, 0).with_a(obj).with_b(1 << seat);
        cx.emit_with(&ev, &[])?;
    }
    if !prog.features().triggers {
        return Ok(());
    }
    let view = cx.d.view();
    let r = cx.g.regions();
    if !r.slots.get(si).is_some_and(|s| hides(prog, s, &view, si)) {
        return Ok(());
    }
    let rows = r.links.len();
    // CR 607.5: what other abilities of `obj` exiled is not hidden by the hideaway it has now.
    let origin = crate::exec::origin(crate::chosen::choices(&r), (0, obj));
    for i in 0..rows {
        let r = cx.g.regions();
        let used = r
            .links_free
            .get(i / 32)
            .is_some_and(|w| w & (1 << (i % 32)) == 0);
        let Some(rec) = r.links.get(i).filter(|_| used) else {
            continue;
        };
        if rec.owner != obj || rec.link > crate::marks::link::CARD.1 {
            continue;
        }
        let by = gx_view::ce::linked::Asker {
            source: obj,
            link: rec.link,
            origin,
        };
        let cells = crate::facts::pair_cells(&r);
        let Some(card) = gx_view::ce::linked::card_of(cells, by, rec)
            .filter(|o| r.slots.get(usize::from(o.slot)).is_some_and(down))
        else {
            continue;
        };
        let ev = Event::new(K::LookAt, 0)
            .with_a(card.to_u32())
            .with_b(1 << seat);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}
