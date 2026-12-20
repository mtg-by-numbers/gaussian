//! Role state-based action check (CR 704.5z, 111.10j).
//!
//! If a permanent has more than one Role controlled by the same player
//! attached to it, each of those Roles except the one with the most recent
//! timestamp is put into its owner's graveyard.

use super::{Facts, Layout, Program, View, obj, on_battlefield, put_bit};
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
    // Engine point `role-subtype-unrecognised` (CR 303.7): wrong, no Aura is a Role.
    if s.attached == ObjRef::NONE.to_u32()
        || prog.role_subtype() == 0
        || gx_state::mutant::on("role-subtype-unrecognised")
    {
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
    for other in gx_state::event::emit::attached_to(f.slots, host) {
        if other == si {
            continue;
        }
        let Some(os) = f.slots.get(other).filter(|x| on_battlefield(f, x)) else {
            continue;
        };
        // Engine point `role-keeps-oldest` (CR 704.5z): wrong, the oldest Role
        // stays and the newer ones go.
        let newer = if gx_state::mutant::on("role-keeps-oldest") {
            os.timestamp < ts
        } else {
            os.timestamp > ts
        };
        if !newer {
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

/// Fixed stack set of host slots already re-tested for Role siblings in the
/// current `sba_cand` refresh. Capped at 16 distinct hosts; beyond 16 distinct
/// hosts, subsequent hosts fall back to re-walking rather than skipping.
pub(super) struct SeenHosts {
    hosts: [u16; 16],
    len: u8,
}

impl SeenHosts {
    const EMPTY: Self = Self {
        hosts: [0; 16],
        len: 0,
    };

    /// Records `host` and returns `true` when it has not been re-tested yet.
    fn insert(&mut self, host: u16) -> bool {
        let n = usize::from(self.len);
        if self.hosts.get(..n).is_some_and(|s| s.contains(&host)) {
            return false;
        }
        if let Some(slot) = self.hosts.get_mut(n) {
            *slot = host;
            self.len += 1;
        }
        true
    }
}

/// When a dirty slot `si` is attached to a live host and the program defines a
/// Role subtype, re-evaluates the `obj::ROLE` bit of each live Role sibling
/// attached to that host so a controller, phasing, subtype or timestamp change
/// on one Role updates every other Role attached to the same permanent
/// (CR 704.5z, 400.7). Each host is walked at most once per refresh via `seen`.
#[cold]
#[inline(never)]
pub(super) fn retest_siblings(
    f: &Facts<'_>,
    sc: &mut [u8],
    v: &View<'_>,
    (lay, prog): (Layout, &dyn Program),
    si: usize,
    live: &mut u32,
    seen: &mut Option<SeenHosts>,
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
    let Ok(host_u16) = u16::try_from(host) else {
        return 0;
    };
    if !seen.get_or_insert(SeenHosts::EMPTY).insert(host_u16) {
        return 0;
    }
    let role_bit = 1u32 << obj::ROLE;
    let mut tested = 0u32;
    for x in gx_state::event::emit::attached_to(f.slots, host) {
        if x == si {
            continue;
        }
        let Some(xs) = f.slots.get(x).filter(|xs| on_battlefield(f, xs)) else {
            continue;
        };
        let Some(xe) = chars::get(v, x).filter(|xe| is_role(prog, xe)) else {
            continue;
        };
        let on = bits_slow(f, v, prog, x, xs, &xe) != 0;
        if on || *live & role_bit != 0 {
            if let Some(set) = sc.get_mut(lay.obj(obj::ROLE)..lay.obj(obj::ROLE + 1)) {
                put_bit(set, x, on);
            }
            if on {
                *live |= role_bit;
            }
        }
        tested += 1;
    }
    tested
}
