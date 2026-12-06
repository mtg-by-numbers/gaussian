//! The program filter of a layer-6 static, read as the layers stand at layer 6
//! (CR 611.3a, 613.1, 613.4).

use gx_prog::filter as pf;
use gx_state::store::d06_layers::{CeEntry, ChEntry};
use gx_state::store::{self, ObjRef};
use gx_view::chars;

use super::WardRead;

/// Whether `e`'s object is on the battlefield, by its signature's zone byte
/// (CR 611.3a, 110.1: a static's scope walks battlefield objects only).
pub(super) fn on_battlefield(e: &ChEntry) -> bool {
    let sig = u128::from_le_bytes(e.signature);
    ((sig >> chars::sig::ZONE) & 0xFF) as u8 == gx_view::ce::part::zone_bit::BATTLEFIELD
}

/// Whether slot `si` (`e` its `chars` entry) passes `ce_e`'s program filter `f`
/// (mirroring `gx_view::chars::scope::program_filter`, CR 611.3a), with the
/// object's power, toughness and keywords as layer 6 stands at `ce_e`.
pub(super) fn passes_part_filter(
    rd: &WardRead<'_>,
    ce_e: &CeEntry,
    f: &pf::Filter,
    you: u8,
    si: usize,
    e: &ChEntry,
    kws: u64,
) -> bool {
    let Some(slot) = rd.slots.get(si) else {
        return false;
    };
    let obj = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    // CR 613.1, 613.4: layer 6 comes before layer 7, so a filter read at
    // layer 6 sees the copiable power and toughness, not the final ones.
    // CR 613.1f, 613.7: it sees the keyword set as the layer-6 walk holds it
    // at this part, not the one the walk ends with.
    let mut at_l6 = chars::with_keywords(e, kws);
    let face = chars::face_of(rd.prog, e.copy);
    (at_l6.power, at_l6.toughness) = (face.power, face.toughness);
    let mut cand = chars::candidate(rd.prog, &at_l6, obj, f, Some(slot));
    // CR 122.1: a scope that counts counters reads the member's (FILT-14).
    chars::fill_counters(&mut cand, f, rd.spill, Some(slot));
    let attached = if f.reads_attached() {
        store::resolve(rd.slots, ObjRef::from_u32(ce_e.src))
            .and_then(|s| rd.slots.get(usize::from(s)))
            .map(|x| x.attached)
            .filter(|&a| a != 0 && store::resolve(rd.slots, ObjRef::from_u32(a)).is_some())
            .unwrap_or(0)
    } else {
        0
    };
    let mut fcx = pf::FilterCx {
        controller: you,
        source: ce_e.src,
        attached,
        source_card: 0,
        protector: crate::chosen::protector_of(rd.slots, ce_e.src),
        ..pf::FilterCx::default()
    };
    // CR 607.2: the static's own choice, read only for an atom that asks for
    // it.
    if f.reads_chosen() {
        crate::chosen::set_cx(
            &mut fcx,
            crate::chosen::marks_in(rd.links, rd.links_free, ce_e.src),
        );
    }
    pf::test(f, &cand, &fcx)
}
