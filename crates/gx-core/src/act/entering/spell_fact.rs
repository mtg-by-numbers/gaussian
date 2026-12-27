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
        // CR 702.51c, 614.1c: the creatures that convoked the spell, times
        // the factor `c.value` holds; a permanent not cast reads 0.
        counted::CONVOKED => {
            let n = if created {
                0
            } else if gx_state::mutant::on("convoked-reads-every-tapped") {
                // Wrong engine: every tapped permanent its controller has.
                tapped_of(g, si)
            } else {
                crate::control::cast::convoke::convoked_count(g, ev.a)
            };
            Some(n.saturating_mul(c.value as u16))
        }
        counted::OPP_DAMAGE => {
            let ctl = super::own::counted_ctl(g, si, ev);
            Some(opp_damage(g, ctl))
        }
        counted::TALLY => {
            let ctl = super::own::counted_ctl(g, si, ev);
            let n = crate::exec::tally::read(g, usize::from(ctl), c.value as u16).unwrap_or(0);
            Some(u16::try_from(n).unwrap_or(u16::MAX))
        }
        _ => None,
    }
}

/// The damage dealt this turn to the opponents of seat `ctl`, added up (CR 702.54b: the total over
/// all of them), 0 for none. One who left since still counts (CR 800.4i).
fn opp_damage<G: EmitStore + ?Sized>(g: &mut G, ctl: u8) -> u16 {
    let id = gx_prog::spell::tally::DAMAGE_TAKEN;
    let seats = crate::exec::seats(g).min(8) as u8;
    let mut total = 0u32;
    for s in 0..seats {
        if s == ctl || crate::exec::tally::forgets_fixed(g, s, id) {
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

/// The tapped permanents controlled by the controller of slot `si` (the wrong
/// engine's read of "the creatures that convoked it", CR 702.51c).
fn tapped_of<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> u16 {
    let r = g.regions();
    let ctl = r.slots.get(si).map_or(0, |s| s.controller());
    let n = r
        .slots
        .iter()
        .enumerate()
        .filter(|&(i, s)| {
            i != si
                && s.controller() == ctl
                && s.zone == gx_state::zone::battlefield(r.n)
                && s.status & gx_state::zone::status::TAPPED != 0
        })
        .count();
    u16::try_from(n).unwrap_or(u16::MAX)
}
