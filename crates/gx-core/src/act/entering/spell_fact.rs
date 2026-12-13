//! The counted entries that read a fact of the entering permanent's own
//! spell, not the objects passing a filter: mana spent to cast it and times
//! it was kicked (CR 601.2h, 702.33d, 614.1c), or a fact of the turn: the
//! damage its controller's opponents were dealt (CR 702.54b). Design:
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
        counted::OPP_DAMAGE => {
            let ctl = if created {
                super::create_owner(ev)
            } else {
                g.regions().slots.get(si).map_or(0, |s| s.controller())
            };
            Some(opp_damage(g, ctl))
        }
        _ => None,
    }
}

/// The damage dealt this turn to the living opponents of seat `ctl`, added up
/// (CR 702.54b: the total over all of them), 0 for none.
fn opp_damage<G: EmitStore + ?Sized>(g: &mut G, ctl: u8) -> u16 {
    let id = gx_prog::spell::tally::DAMAGE_TAKEN;
    let seats = crate::exec::seats(g).min(8) as u8;
    let mut total = 0u32;
    for s in 0..seats {
        if s == ctl || crate::exec::each::left(g, s) {
            continue;
        }
        let n = crate::exec::tally::read(g, usize::from(s), id).unwrap_or(0);
        // Engine point: wrong, the most one opponent took, not the total.
        total = if gx_state::mutant::on("bloodthirst-x-takes-one") {
            total.max(n)
        } else {
            total.saturating_add(n)
        };
    }
    u16::try_from(total).unwrap_or(u16::MAX)
}
