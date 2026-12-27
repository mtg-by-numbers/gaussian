//! Phase 1's order of questions (CR 101.4; 07 "Decider"): the staged batch
//! sorted by decider in APNAP order.

use super::{Event, K, MAX_ROWS, ReplError, Rows, probe, repl_index};
use gx_state::event::EmitStore;
use gx_view::derive::{Buffer, PullCx, Source};

/// The APNAP rank of the creating `ZoneMove` row(s) in `prev` that make an
/// uncommitted object referenced by `ev` (CR 614.12, 122.6, 701.58f, 614.1c),
/// if any. Returns `None` when `ev` names only already-live objects so it
/// receives its own decider's rank.
///
/// For `Attach`, both `ev.a` and `ev.b` are checked and the maximum creator
/// rank is returned so `Attach` never rotates ahead of either creator.
fn creator_rank<G: EmitStore + ?Sized>(
    g: &mut G,
    prev: &[Event],
    rank: &[u8],
    ev: &Event,
) -> Option<u8> {
    let made = |g: &mut G, obj: u32| -> Option<u8> {
        let r = g.regions();
        let m = prev.iter().rposition(|mv| r.makes(Some(mv), obj))?;
        rank.get(m).copied()
    };
    let turned = |obj: u32| -> Option<u8> {
        let m = prev
            .iter()
            .rposition(|sf| crate::act::entering::turn::is_turn(sf) && sf.a == obj)?;
        rank.get(m).copied()
    };
    match ev.event_kind() {
        Some(K::Attach) => match (made(g, ev.a), made(g, ev.b)) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(r), None) | (None, Some(r)) => Some(r),
            (None, None) => None,
        },
        Some(K::TurnFaceDown) => made(g, ev.a),
        Some(K::SetFace) if ev.cause == gx_state::event::emit::face_change::MELD => made(g, ev.a),
        Some(K::ZoneMove) if ev.cause == gx_state::zone::Cause::Cease as u8 && ev.b != 0 => {
            made(g, ev.b)
        }
        Some(K::AddCounters | K::Designate) if ev.a != 0 => made(g, ev.a).or_else(|| turned(ev.a)),
        Some(K::LinkSet)
            if crate::act::entering::chosen::names_made_object(ev)
                && !(crate::mana::spent::is_carry(ev)
                    && gx_state::mutant::on("mana-record-ranked-alone")) =>
        {
            made(g, ev.a).or_else(|| turned(ev.a))
        }
        // The card a land asks for stands right after the question (CR 614.1c, 701.20a): they are one
        // choice, and what is not shown is dropped with it.
        Some(K::Reveal)
            if prev
                .last()
                .is_some_and(crate::act::entering::chosen::asks_reveal)
                && !gx_state::mutant::on("shown-card-ranked-alone") =>
        {
            rank.last().copied()
        }
        _ => None,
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
    // Most batches are small: they do not clear a rank for each of `MAX_ROWS`.
    let (mut few, mut many) = ([0u8; 64], None);
    let rank: &mut [u8] = match rows.n {
        0..=64 => &mut few,
        _ => many.insert([0u8; MAX_ROWS]),
    };
    let (mut sorted, mut last) = (true, 0u8);
    // CR 613.7m: moves onto the battlefield rank by the seat they enter under.
    let mut stamped = 0usize;
    for i in 0..rows.n {
        let ev = *rows.ev.get(i).ok_or(ReplError::Staging)?;
        let prev = rows.ev.get(..i).unwrap_or(&[]);
        let prev_rank = rank.get(..i).unwrap_or(&[]);
        let k = if let Some(cr) = (i > 0)
            .then(|| creator_rank(g, prev, prev_rank, &ev))
            .flatten()
        {
            cr
        } else if let Some(seat) = crate::act::entering::stamps::enters_seat(g, &ev) {
            stamped += 1;
            u8::try_from(crate::act::entering::stamps::rank_of(g, seat)).unwrap_or(u8::MAX)
        } else {
            let seat = usize::from(super::decider_in(g, &ch, &ev, rows.rows()));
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
                !repl_index::is_empty(&probe(
                    g,
                    pcx.prog,
                    &idx,
                    &ch,
                    &ev,
                    &rows.applied_of(i),
                    rows.rows(),
                ))
            })
    };
    if sorted || (stamped < 2 && !hears(g, rows)) {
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
