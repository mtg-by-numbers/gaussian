//! `gx-core::facts`: the facts word of an object, live or departed (D-ARCH1).
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md)
//! ("Facts word and seat facts"); the registry is [`gx_state::facts`]. A live
//! object's word is `facts[slot]`. A departed one keeps it as the kick bits are
//! kept (CR 608.2h): the `Lki` row the resolving object holds.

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
    crate::act::lki::held_lki_facts(g, group, obj)
        .filter(|&w| w != 0)
        .unwrap_or(0)
}

/// `GET` of a gift, alternative-cost or renowned flag of a facts word (CR
/// 702.174, 118.9, 702.112b).
pub fn flag_prop(w: u64, p: u8) -> u32 {
    use gx_prog::filter::prop;
    match p {
        prop::GIFT_PROMISED => u32::from(get(w, gx_state::facts::GIFT) != 0),
        prop::ALT_PAID => u32::from(get(w, gx_state::facts::ALT) != 0),
        _ => renowned(w),
    }
}

/// `GET #RENOWNED` of a facts word (CR 702.112b): 1 when it carries the
/// renowned designation. Engine point: the read is 0, so a re-test of "if it
/// isn't renowned" on resolution always passes.
pub fn renowned(w: u64) -> u32 {
    u32::from(
        get(w, gx_state::facts::RENOWNED) != 0 && !gx_state::mutant::on("renown-recheck-unseen"),
    )
}
