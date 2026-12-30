//! Saga final-chapter SBA trigger filter (CR 715.4, 704.5s).
//!
//! `sba_cand` marks every Saga whose lore count has reached its final
//! chapter number in [`obj::SAGA_FINAL`] without reading `PENDING` or
//! `STACK`. At gather (`control::sba`), this helper clears a candidate that
//! is the source of a chapter ability that has triggered and not yet left
//! the stack. Another triggered ability of the Saga does not hold it.

use gx_state::event::{EmitStore, push_ability};
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Program, View};
use gx_view::sba_cand::obj;

use super::{H, SETS, has, put_bit};
use crate::trigger::program::chapter::number_of;

/// Summary bitmask for the Saga final-chapter check (CR 704.5s).
pub(super) const MASK: u32 = 1 << obj::SAGA_FINAL;

/// Clears every Saga in `body`'s [`obj::SAGA_FINAL`] set that is the source
/// of a pending chapter ability or a chapter ability on the stack (CR 715.4).
/// Returns whether at least one candidate remains.
#[cold]
#[inline(never)]
pub(super) fn filter_chapters<G: EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    v: &View<'_>,
    body: &mut [u8],
    sb: usize,
) -> bool {
    let at = SETS - H + obj::SAGA_FINAL * sb;
    let Some(set) = body.get_mut(at..at + sb) else {
        return false;
    };
    let copies = chars::copies(v.ce_orders);
    let r = g.regions();
    let patches = &*r.patches;
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
    let mut kept = false;
    for si in 0..usize::from(r.header.slot_high) {
        if !has(set, si) {
            continue;
        }
        let Some(s) = r.slots.get(si) else {
            continue;
        };
        let obj_ref = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        let mut faces = chars::ability_faces(prog, (copies, patches), s, v.chars, si);
        let held = faces.any(|(card, face)| {
            // Engine point (CR 715.4): only the final chapter ability holds it.
            let last = gx_state::mutant::on("saga-hold-final-only")
                .then(|| prog.final_chapter(card, face));
            // Engine point (CR 704.5s): wrong, any triggered ability of the
            // Saga holds it, not only a chapter ability.
            let any = gx_state::mutant::on("saga-held-by-any-trigger");
            let chapter = |routine: u16| {
                if any {
                    return true;
                }
                let k = number_of(prog, card, face, routine);
                k > 0 && last.is_none_or(|f| k == f)
            };
            r.pending.iter().enumerate().any(|(i, p)| {
                r.pending_free
                    .get(i / 32)
                    .is_some_and(|w| w & (1 << (i % 32)) == 0)
                    && p.source == obj_ref
                    && chapter(p.ability)
            }) || stack.iter().any(|&st| {
                r.slots.get(usize::from(st)).is_some_and(|x| {
                    x.stack_source == obj_ref
                        && x.cast_flags & push_ability::ACTIVATED == 0
                        && chapter(x.stack_ability)
                })
            })
        });
        if held && !gx_state::mutant::on("saga-hold-ignores-stack") {
            put_bit(set, si, false);
        } else {
            kept = true;
        }
    }
    kept
}
