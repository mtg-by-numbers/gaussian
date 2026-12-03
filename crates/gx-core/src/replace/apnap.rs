//! Phase 1's order of questions (CR 101.4; 07 "Decider"): the staged batch
//! sorted by decider in APNAP order.

use super::{Event, K, MAX_ROWS, ReplError, Rows, SEAT_NONE, decider, probe, repl_index};
use gx_state::event::EmitStore;
use gx_view::derive::{Buffer, PullCx, Source};

/// Whether row `ev` belongs to the move right before it: an `Attach`, an
/// entering `TurnFaceDown`, or an object row of the move (`AddCounters`, or
/// one of the chosen-type and chosen-colour marks of
/// `act::entering::chosen`) names the object that move makes (CR 614.12,
/// 122.6, 701.58f, 614.1c), so the two stay together.
fn names_made_row<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    match ev.event_kind() {
        Some(K::Attach) => true,
        Some(K::TurnFaceDown) => super::slot_of(g, ev.a).is_none(),
        Some(K::AddCounters | K::Designate) => ev.seat() == SEAT_NONE,
        Some(K::LinkSet) => crate::act::entering::names_moved(ev),
        _ => false,
    }
}

/// Puts the staged batch in APNAP order of its deciders (CR 101.4, 616.1;
/// 07 "Decider"): the active player's rows first, then each other seat's in
/// turn order, so the choices are asked in that order. The sort is stable (a
/// seat's rows keep their order), and a move stays with the rows that name
/// the object it makes. A batch already in order, or one nothing will ask
/// about (no `repl_index` entry hears a row and no staged entry choice waits
/// for an answer), is left as proposed.
pub fn apnap_order<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    if rows.n < 2 {
        return Ok(());
    }
    repl_index::refresh_only(g, d, &pcx.prog, &mut pcx.work)?;
    let dv: &G::Derived = d;
    let idx = repl_index::read(dv)?;
    let ch = dv.view();
    let (seats, active) = {
        let r = g.regions();
        (r.n.max(1), usize::from(r.turn_plan.active) % r.n.max(1))
    };
    let mut rank = [0u8; MAX_ROWS];
    let (mut sorted, mut last) = (true, 0u8);
    for i in 0..rows.n {
        let ev = *rows.ev.get(i).ok_or(ReplError::Staging)?;
        let k = if i > 0 && names_made_row(g, &ev) {
            last
        } else {
            let seat = usize::from(decider(g, &ch, &ev));
            u8::try_from((seat + seats - active) % seats).unwrap_or(u8::MAX)
        };
        sorted &= k >= last;
        last = k;
        *rank.get_mut(i).ok_or(ReplError::Staging)? = k;
    }
    let hears = |g: &mut G, rows: &Rows<'_>| {
        // A staged entry choice is a question the batch will ask whatever the
        // index says (CR 614.12a), so a row still waiting for its answer makes
        // the batch heard without a `repl_index` probe (CR 101.4).
        rows.rows()
            .iter()
            .any(crate::act::entering::chosen::pending)
            || (0..rows.n).any(|i| {
                let ev = rows.ev.get(i).copied().unwrap_or(Event::ZERO);
                !repl_index::is_empty(&probe(g, &idx, &ch, &ev, &rows.applied_of(i), rows.rows()))
            })
    };
    if sorted || !hears(g, rows) {
        return Ok(());
    }
    // Stable in-place insertion sort of `0..rows.n` by `rank`, moving `ev`
    // and `applied` together (at most `MAX_ROWS` rows); keeps `rows.result`.
    for i in 1..rows.n {
        let Some(&rk) = rank.get(i) else {
            break;
        };
        let mut j = i;
        while j > 0 && rank.get(j - 1).is_some_and(|&prev| prev > rk) {
            j -= 1;
        }
        if j < i {
            if let Some(s) = rank.get_mut(j..=i) {
                s.rotate_right(1);
            }
            if let Some(s) = rows.ev.get_mut(j..=i) {
                s.rotate_right(1);
            }
            if let Some(s) = rows.applied.get_mut(j..=i) {
                s.rotate_right(1);
            }
        }
    }
    Ok(())
}
