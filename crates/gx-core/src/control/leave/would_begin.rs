//! CR 800.4m: a departed seat's "until your next turn" effects last until
//! that turn would have begun; what phased out under its control waits for the
//! same point (CR 702.26n).
//!
//! The `Game` frame chooses every turn. Where it passes over a seat that has
//! left, that seat's turn would have begun: either a queued extra turn of the
//! seat at the head of the queue (the one the frame drops, CR 800.4j), or a
//! seat the normal turn order skips. [`end_skipped_turns`] ends the seat's
//! records and shield rows there, through [`step::end_turn_start`] as a turn
//! that begins would.

use super::super::{Ctx, GameStore, StepError, step};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

/// Ends the "until your next turn" durations of every departed seat the next
/// turn choice passes over. `last` is the frame's latest normal turn's seat
/// and `first` marks the first normal turn (the frame's `from` is `last` then,
/// else `last + 1`). Returns `true` when a `CeEnd` batch waits in a `Replace`
/// frame: the caller returns and the frame re-runs, recomputing the same set
/// (an ended record is not live, so the rest ends and nothing restages).
///
/// A future duration naming a point in a seat's next turn ends through the
/// same [`step::end_turn_start`] call.
pub fn end_skipped_turns<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    last: u8,
    first: bool,
) -> Result<bool, StepError> {
    let n = cx.seats();
    let live = cx.live_mask();
    let all = ((1u16 << n) - 1) as u8;
    if live == all {
        return Ok(false);
    }
    let mut done = 0u8;
    let mut normal = true;
    // The queued extra turns at the head that belong to departed seats.
    let (count, entries) = {
        let p = &*cx.g.regions().turn_plan;
        (p.n_extra() as usize, p.extra_turns)
    };
    for s in entries.iter().step_by(2).take(count).copied() {
        if live & (1 << (s & 7)) != 0 {
            normal = false;
            break;
        }
        if done & (1 << (s & 7)) == 0 {
            done |= 1 << (s & 7);
            if end_one(cx, f, s & 7)? {
                return Ok(true);
            }
        }
    }
    if normal {
        let from = last as usize + usize::from(!first);
        return passed_over(cx, f, (from, live), done);
    }
    Ok(false)
}

/// The normal turn order from seat `from`: ends the records of every departed
/// seat it passes over before the first live seat (`done`: the seats already
/// ended). `true` when a batch waits in a `Replace` frame.
fn passed_over<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    (from, live): (usize, u8),
    mut done: u8,
) -> Result<bool, StepError> {
    let n = cx.seats();
    for k in 0..n {
        let s = ((from + k) % n) as u8;
        if live & (1 << s) != 0 {
            // Engine point (CR 800.4m): wrong, the next turn's choice ends
            // every departed seat's records, not only those it passes over.
            if gx_state::mutant::on("leaver-records-end-at-next-turn") {
                continue;
            }
            break;
        }
        if done & (1 << s) == 0 {
            done |= 1 << s;
            if end_one(cx, f, s)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// One departed seat's turn begins: its records end. `true` when the batch
/// waits in a `Replace` frame.
fn end_one<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    seat: u8,
) -> Result<bool, StepError> {
    if super::super::phasing::leaver_turn_passed(cx, seat)? {
        return Ok(true);
    }
    let (_, ended) = step::end_turn_start(cx, f, seat)?;
    if cx.top().map(|t| t.at) != Some(f) {
        return Ok(true);
    }
    Ok(ended && super::super::follow::sync(cx)?)
}
