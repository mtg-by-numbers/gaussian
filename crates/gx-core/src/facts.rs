//! `gx-core::facts`: the facts word of an object, live or departed (D-ARCH1).
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md)
//! ("Facts word and seat facts"); the registry is [`gx_state::facts`]. A live
//! object's word is `facts[slot]`. A departed one keeps it as the kick bits are
//! kept (CR 608.2h): the resolving stack ability's source snapshot in the
//! `choices` pool, then the `Lki` row the resolving object holds, then none.

pub use gx_state::facts::{Field, get};

use gx_state::event::EmitStore;

/// The facts word of `obj` (CR 400.7, 608.2h): its live word, else the word it
/// had when it left, else 0.
pub fn of<G: EmitStore + ?Sized>(g: &mut G, group: Option<u16>, obj: u32) -> u64 {
    if obj == 0 {
        return 0;
    }
    {
        let r = g.regions();
        let found = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(obj));
        if let Some(si) = found {
            return r.facts.get(usize::from(si)).copied().unwrap_or(0);
        }
    }
    crate::act::lki::top_source_snap_facts(g, obj)
        .filter(|&w| w != 0)
        .or_else(|| crate::act::lki::held_lki_facts(g, group, obj))
        .filter(|&w| w != 0)
        .unwrap_or(0)
}
