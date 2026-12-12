//! Siege 0-defense SBA trigger filter (CR 310.7, 704.5v).
//!
//! `sba_cand` marks every battlefield Siege with 0 defense counters in
//! [`obj::SIEGE_DEFENSE`] without reading `PENDING` or `STACK`, keeping
//! non-Siege games free of those dirty facets. At gather (`control::sba`),
//! this helper clears any candidate Siege that is currently the source of a
//! triggered ability waiting to be put on the stack or still on the stack.

use gx_state::event::{EmitStore, push_ability};
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::sba_cand::obj;

use super::{H, SETS, bits, put_bit};

/// Summary bitmask for the Siege 0-defense check (CR 704.5v).
pub(super) const MASK: u32 = 1 << obj::SIEGE_DEFENSE;

/// Clears every candidate in `body`'s set of check `c` (a Siege at 0 defense,
/// [`obj::SIEGE_DEFENSE`]; a dungeon on its bottom room, [`obj::DUNGEON_DONE`])
/// that is the source of a pending triggered ability or a triggered ability on
/// the stack (CR 310.7, 704.5v, 309.6, 704.5t). Returns whether at least one
/// candidate remains.
#[cold]
#[inline(never)]
pub(super) fn filter_triggered<G: EmitStore>(
    g: &mut G,
    body: &mut [u8],
    sb: usize,
    c: usize,
) -> bool {
    let at = SETS - H + c * sb;
    let Some(set) = body.get_mut(at..at + sb) else {
        return false;
    };
    let r = g.regions();
    let hi = usize::from(r.header.slot_high);
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
    let mut kept = false;
    let mut clear = [0u16; 32];
    let mut nc = 0usize;
    for si in bits(set, hi) {
        let Some(s) = r.slots.get(si) else {
            continue;
        };
        let obj_ref = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        let in_pending = r.pending.iter().enumerate().any(|(i, p)| {
            r.pending_free
                .get(i / 32)
                .is_some_and(|w| w & (1 << (i % 32)) == 0)
                && p.source == obj_ref
        });
        let on_stack = !in_pending
            && stack.iter().any(|&st| {
                r.slots.get(usize::from(st)).is_some_and(|x| {
                    x.stack_source == obj_ref && x.cast_flags & push_ability::ACTIVATED == 0
                })
            });
        if in_pending || on_stack {
            if let Some(dst) = clear.get_mut(nc) {
                *dst = si as u16;
                nc += 1;
            }
        } else {
            kept = true;
        }
    }
    for &si in clear.iter().take(nc) {
        put_bit(set, usize::from(si), false);
    }
    // Overflow safety: if more than 32 Sieges were filtered in one pass, clear
    // any remaining triggered ones in a second scan.
    if nc == clear.len() {
        kept = false;
        for si in 0..hi {
            if !super::has(set, si) {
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
            let active = r.pending.iter().enumerate().any(|(i, p)| {
                r.pending_free
                    .get(i / 32)
                    .is_some_and(|w| w & (1 << (i % 32)) == 0)
                    && p.source == obj_ref
            }) || stack.iter().any(|&st| {
                r.slots.get(usize::from(st)).is_some_and(|x| {
                    x.stack_source == obj_ref && x.cast_flags & push_ability::ACTIVATED == 0
                })
            });
            if active {
                put_bit(set, si, false);
            } else {
                kept = true;
            }
        }
    }
    kept
}
