//! The counted entries that read a fact of the entering permanent's own
//! spell, not the objects passing a filter: mana spent to cast it and times
//! it was kicked (CR 601.2h, 702.33d, 614.1c). Design:
//! [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::enter::counted;
use gx_prog::spell::Cond;
use gx_state::event::{EmitStore, Event};
use gx_state::zone::Cause;

/// The amount of counted entry `c` when it reads a spell fact (`None` for a
/// filter count). A token ([`Cause::Create`]) or a permanent put onto the
/// battlefield was not cast, so it reads 0.
pub(super) fn read<G: EmitStore + ?Sized>(
    g: &mut G,
    c: &Cond,
    si: usize,
    ev: &Event,
) -> Option<u16> {
    let created = ev.cause == Cause::Create as u8;
    match c.cmp {
        counted::KICKS => {
            let n = if created {
                0
            } else {
                g.regions()
                    .slots
                    .get(si)
                    .map_or(0, crate::act::lki::slot_kicks)
            };
            let n = gx_prog::casting::kick::total(n);
            Some(if gx_state::mutant::on("kick-entry-one") {
                n.min(1)
            } else {
                n
            })
        }
        counted::MANA_SPENT => {
            let obj = if created { 0 } else { ev.a };
            let n = crate::mana::spent::read(g, None, obj, c.value as u8);
            Some(u16::try_from(n).unwrap_or(u16::MAX))
        }
        _ => None,
    }
}
