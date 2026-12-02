//! Role state-based action check (CR 704.5z, 111.10j).
//!
//! If a permanent has more than one Role controlled by the same player
//! attached to it, each of those Roles except the one with the most recent
//! timestamp is put into its owner's graveyard.

use super::{Facts, Layout, Program, View, obj, obj_bits, on_battlefield, put_slot};
use crate::chars;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::ChEntry;

/// Whether the object represented by `e` currently has the Role enchantment
/// subtype (CR 704.5z, layer 4 aware). Costs one compare when the program
/// defines no Role subtype.
#[inline]
pub fn is_role(prog: &dyn Program, e: &ChEntry) -> bool {
    let role = prog.role_subtype();
    role != 0 && chars::subtypes(prog, e).contains(&role)
}

/// Role SBA bit (`1 << obj::ROLE`) for a battlefield permanent `s` at slot
/// `si` with characteristics `e` (CR 704.5z). Unattached objects and programs
/// with no Role subtype return 0 immediately.
#[inline]
pub(super) fn bits(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    si: usize,
    s: &Slot,
    e: &ChEntry,
) -> u32 {
    if s.attached == ObjRef::NONE.to_u32() || prog.role_subtype() == 0 {
        0
    } else {
        bits_slow(f, v, prog, si, s, e)
    }
}

#[cold]
#[inline(never)]
fn bits_slow(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    si: usize,
    s: &Slot,
    e: &ChEntry,
) -> u32 {
    let role = prog.role_subtype();
    if !chars::subtypes(prog, e).contains(&role) {
        return 0;
    }
    let Some(host) = f
        .resolve(s.attached)
        .filter(|&h| f.slots.get(h).is_some_and(|x| on_battlefield(f, x)))
    else {
        return 0;
    };
    let ctl = e.controller();
    let ts = s.timestamp;
    for other in gx_state::event::emit::chain_of(f.slots, host) {
        if other == si {
            continue;
        }
        let Some(os) = f.slots.get(other).filter(|x| on_battlefield(f, x)) else {
            continue;
        };
        if os.timestamp <= ts {
            continue;
        }
        let Some(oe) = chars::get(v, other) else {
            continue;
        };
        if oe.controller() == ctl && chars::subtypes(prog, &oe).contains(&role) {
            return 1 << obj::ROLE;
        }
    }
    0
}

/// When a dirty slot `si` is attached to a host and the program defines a
/// Role subtype, re-tests its sibling attachments on that host so a
/// controller, phasing, subtype or timestamp change on one Role updates
/// every other Role attached to the same permanent (CR 704.5z).
#[cold]
#[inline(never)]
pub(super) fn retest_siblings(
    f: &Facts<'_>,
    sc: &mut [u8],
    v: &View<'_>,
    lay: Layout,
    prog: &dyn Program,
    si: usize,
    live: &mut u32,
) -> u32 {
    let Some(s) = f
        .slots
        .get(si)
        .filter(|s| s.attached != ObjRef::NONE.to_u32())
    else {
        return 0;
    };
    let Some(host) = f.resolve(s.attached) else {
        return 0;
    };
    let mut tested = 0u32;
    for x in gx_state::event::emit::chain_of(f.slots, host) {
        if x == si {
            continue;
        }
        let xb = obj_bits(f, v, prog, x);
        put_slot(sc, lay, x, xb, *live);
        *live |= xb;
        tested += 1;
    }
    tested
}
