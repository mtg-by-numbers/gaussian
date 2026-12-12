//! `gx-core::control::sba::prepared`: the one copy off the stack the 704.5e
//! check spares (CR 723.3c, 707.10).
//!
//! A prepared permanent's copy of its prepare spell waits in exile with a
//! `marks::link::PREPARED_COPY` row valued with the permanent's link tag
//! (`exec::prepare`). The copy is a candidate of the check like any other
//! (its status has `COPY`); the pass skips it while its permanent is on the
//! battlefield, phased in and prepared, and ceases it at the first pass after
//! that stops being true.
//!
//! Cost: nothing when the links pool holds no row; else one pass over the
//! used rows and, for a row of the copy, one walk of the slots.

use gx_state::facts;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::zone::{self, status};

use crate::marks::link::PREPARED_COPY;
use crate::marks::used_rows;
use crate::trigger::link::tag;

/// The pools [`holds`] reads.
#[derive(Clone, Copy)]
pub(crate) struct Pools<'a> {
    pub(crate) slots: &'a [Slot],
    pub(crate) links: &'a [LinkedAbilityRecord],
    pub(crate) links_free: &'a [u32],
    pub(crate) facts: &'a [u64],
    pub(crate) n: usize,
}

impl<'a> Pools<'a> {
    pub(crate) fn new(
        slots: &'a [Slot],
        links: &'a [LinkedAbilityRecord],
        links_free: &'a [u32],
        facts: &'a [u64],
        n: usize,
    ) -> Self {
        Self {
            slots,
            links,
            links_free,
            facts,
            n,
        }
    }
}

/// The controller and object of the live prepared permanent the exile object
/// `copy` is the copy of: on the battlefield, phased in and prepared.
pub(crate) fn permanent_of(p: Pools<'_>, copy: ObjRef) -> Option<(u8, ObjRef)> {
    if crate::control::step::none_used(p.links_free, p.links.len()) {
        return None;
    }
    let me = copy.to_u32();
    let bf = zone::battlefield(p.n);
    used_rows(p.links_free, p.links.len())
        .filter_map(|i| p.links.get(i))
        .filter(|rec| rec.owner == me && rec.link == PREPARED_COPY)
        .find_map(|rec| {
            p.slots.iter().enumerate().find_map(|(si, s)| {
                let o = ObjRef {
                    slot: si as u16,
                    incarnation: s.incarnation,
                };
                (s.zone == bf
                    && s.status & status::PHASED_OUT == 0
                    && tag(o.to_u32()) == rec.value
                    && p.facts
                        .get(si)
                        .is_some_and(|&f| facts::get(f, facts::PREPARED) != 0))
                .then_some((s.controller(), o))
            })
        })
}

/// Whether the object `copy` in exile is the live copy of a prepared permanent.
pub(super) fn holds(p: Pools<'_>, copy: ObjRef) -> bool {
    permanent_of(p, copy).is_some()
}

/// The slot of the copy in exile that belongs to the prepared permanent `perm`
/// (CR 723.3c), for a harness that names the copy by its permanent.
pub fn copy_slot<G: gx_state::event::EmitStore>(g: &mut G, perm: ObjRef) -> Option<u16> {
    let r = g.regions();
    let want = tag(perm.to_u32());
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .find(|rec| rec.link == PREPARED_COPY && rec.value == want)
        .map(|rec| ObjRef::from_u32(rec.owner).slot)
}
