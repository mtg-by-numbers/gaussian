//! A departing holder's designations pass on (CR 726.4, 727.4, 800.4a).
//!
//! The active seat takes the monarch and the initiative at the same time the
//! holder leaves; when it is leaving, or there is no active seat, the next
//! seat in turn order that stays does. When no seat stays, the designation
//! ends with its holder.

use gx_state::event::emit::protector_of;
use gx_state::event::{Event, EventKind as K, designation};
use gx_state::zone;

use super::{GameStore, Leavers, Rows, StepError, obj_u32, seat_in, tail_state};
use crate::control::priority::apnap;
use crate::control::step::active;

/// Stages, after `SeatLeaves`, the `Undesignate` of each of `lv`'s
/// designations of the monarch and the initiative and the `Designate` that
/// hands it over (the same batch, so the same time), plus `Undesignate`
/// clearing any battle's protector when its protector is leaving (CR 310.11).
pub(super) fn handover<G: GameStore>(
    g: &mut G,
    lv: &Leavers<'_>,
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let n = {
        let r = g.regions();
        let seats = r.header.seat_fields.first().copied().unwrap_or(0) as usize;
        let k = if (1..=r.n).contains(&seats) {
            seats
        } else {
            r.n
        };
        k.min(8)
    };
    let (_, left) = tail_state(g);
    let stays = (0..n as u8)
        .filter(|&s| left & (1 << s) == 0 && !seat_in(lv.mask, s))
        .fold(0u8, |m, s| m | 1 << s);
    // Engine point (CR 726.4): the active seat inherits even while leaving.
    let heirs = if gx_state::mutant::on("monarch-heir-leaving-active") {
        stays | 1 << active(g)
    } else {
        stays
    };
    let heir = apnap(active(g), heirs, n).next();
    for id in [designation::MONARCH, designation::INITIATIVE] {
        let holder = (0..n as u8).find(|&s| {
            seat_in(lv.mask, s)
                && g.regions()
                    .seats
                    .get(usize::from(s))
                    .is_some_and(|x| x.designations & (1 << id) != 0)
        });
        let Some(holder) = holder else { continue };
        let c = u32::from(id);
        rows.push(Event::new(K::Undesignate, 0).with_seat(holder).with_c(c))?;
        // Engine point (CR 726.4): the crown passes on from the leaver's seat.
        let heir = if gx_state::mutant::on("monarch-heir-after-holder") {
            apnap(holder, stays, n).next()
        } else {
            heir
        };
        if let Some(h) = heir {
            rows.push(Event::new(K::Designate, 0).with_seat(h).with_c(c))?;
        }
    }
    // CR 310.11: if a battle's protector leaves the game, that battle has no
    // protector; SBA 704.5x then re-chooses one when it is not being attacked.
    let f = g.facts();
    let bf = zone::battlefield(f.n);
    for (i, s) in f.slots.iter().enumerate().take(f.slot_high) {
        if lv.here(s, i)
            && s.zone == bf
            && !seat_in(lv.mask, s.owner())
            && protector_of(s.cmdr).is_some_and(|p| seat_in(lv.mask, p))
        {
            rows.push(
                Event::new(K::Undesignate, 0)
                    .with_a(obj_u32(i, s.incarnation))
                    .with_c(u32::from(designation::PROTECTOR)),
            )?;
        }
    }
    Ok(())
}
