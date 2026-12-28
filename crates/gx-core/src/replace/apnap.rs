//! Phase 1's order of questions (CR 101.4; 07 "Decider"): the staged batch
//! sorted by decider in APNAP order.

use super::{Event, K, MAX_ROWS, ReplError, Rows, probe, repl_index};
use gx_state::event::EmitStore;
use gx_view::derive::{Buffer, PullCx, Source, View};

/// Engine point (CR 101.4, wrong): the early choices of all players come before any order.
pub(crate) fn choices_first() -> bool {
    gx_state::mutant::on("early-choice-before-any-order")
}

/// Whether `ev` belongs to `before`, the row right before it, and has no place of its own in the order: the
/// one list of such rows. A row that names an object of the batch is not here, it is found by that name
/// ([`creator_rank`]).
fn belongs(before: &Event, ev: &Event) -> bool {
    match ev.event_kind() {
        // The card a land asks for and the question are one choice: what is not shown is dropped with it
        // (CR 614.1c, 701.20a).
        Some(K::Reveal) => {
            crate::act::entering::chosen::asks_reveal(before)
                && !gx_state::mutant::on("shown-card-ranked-alone")
        }
        // What a permanent is as it enters follows its move, where the replacement effects read it
        // (CR 611.2e, 614.12).
        Some(K::CeAdd) => {
            crate::act::entering::changed::is(ev)
                && !gx_state::mutant::on("entry-effect-ranked-alone")
        }
        _ => false,
    }
}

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
        _ if prev.last().is_some_and(|before| belongs(before, ev)) => rank.last().copied(),
        _ => None,
    }
}

/// Writes the APNAP rank of each row of `rows` into `rank`: whether they stand in that order, and how many of
/// them put an object onto the battlefield.
#[inline(always)]
fn rank_rows<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &Rows<'_>,
    rank: &mut [u8],
) -> Result<(bool, usize), ReplError> {
    let (seats, active) = {
        let r = g.regions();
        (r.n.max(1), usize::from(r.turn_plan.active) % r.n.max(1))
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
            let seat = usize::from(super::decider_in(g, ch, &ev, rows.rows()));
            u8::try_from((seat + seats - active) % seats).unwrap_or(u8::MAX)
        };
        sorted &= k >= last;
        last = k;
        *rank.get_mut(i).ok_or(ReplError::Staging)? = k;
    }
    Ok((sorted, stamped))
}

/// The row phase 1 stops at for a choice still open in `rows`, so that the players choose in turn order (CR
/// 101.4): the first row of the player whose early choice (`entering::chosen::ahead_pending`) is the first one, as
/// the players before them order what applies to their own rows first; or, when it comes first, the first row
/// after those of a player with any other choice open, which that player makes once theirs are in order.
/// `None` when nothing is to be asked before phase 1 is over.
#[cold]
#[inline(never)]
pub(crate) fn early_turn<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &Rows<'_>,
) -> Result<Option<usize>, ReplError>
where
    G::Derived: Buffer,
{
    use crate::act::entering::chosen::ahead_pending;
    let plain = later_choice(rows);
    let Some(mark) = rows.rows().iter().position(ahead_pending) else {
        let Some(i) = plain else { return Ok(None) };
        let mut rank = [0u8; MAX_ROWS];
        turn_ranks(g, d, pcx, rows, &mut rank)?;
        return Ok(behind(&rank, i, rows.n));
    };
    if choices_first() {
        return Ok(Some(0));
    }
    // A batch about one player, or whose first rows are that player's, has nothing to order before.
    let seat_of = |g: &mut G, ev: Option<&Event>| {
        ev.and_then(|ev| crate::act::entering::stamps::enters_seat(g, ev))
    };
    let mv = move_of(rows, mark);
    let first = seat_of(g, rows.rows().first());
    if first.is_some() && first == seat_of(g, mv.and_then(|i| rows.rows().get(i))) {
        return Ok(Some(0));
    }
    let mut rank = [0u8; MAX_ROWS];
    turn_ranks(g, d, pcx, rows, &mut rank)?;
    // Engine point (CR 101.4, wrong): the place of the mark counts, behind a token of another player.
    let mv = mv.filter(|_| !gx_state::mutant::on("early-turn-at-the-mark"));
    let at = mv.unwrap_or(mark);
    let whose = rank.get(at).copied();
    let other = (0..at).rev().find(|&i| rank.get(i).copied() != whose);
    let first = other.map_or(0, |i| i + 1);
    let before = plain.and_then(|i| behind(&rank, i, rows.n));
    Ok(Some(before.map_or(first, |b| b.min(first))))
}

/// Whether a choice of a player before the one who creates the token of row `at` is still open: they make it
/// before that player chooses anything for the token (CR 101.4). A token made in place of a death joins the
/// batch while phase 1 runs, so the stop found as it began ([`early_turn`]) knows nothing of it.
#[cold]
#[inline(never)]
pub(super) fn waits_for_earlier<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &Rows<'_>,
    at: usize,
) -> bool {
    use crate::act::entering::stamps::{enters_seat, rank_of};
    // Engine point (CR 101.4, wrong): the player who creates the token chooses first.
    if gx_state::mutant::on("token-before-an-earlier-choice") {
        return false;
    }
    let mut rank = |i: usize| {
        let seat = rows.rows().get(i).and_then(|ev| enters_seat(g, ev))?;
        Some(rank_of(g, seat))
    };
    let Some(mine) = rank(at) else { return false };
    (rows.rows().iter().enumerate())
        .filter(|(_, r)| crate::act::entering::chosen::pending(r))
        .filter_map(|(i, _)| move_of(rows, i).filter(|&mv| mv < at))
        .any(|mv| rank(mv).is_some_and(|r| r < mine))
}

/// The row of the move that brings the object of the mark at row `mark`. Tokens made for others can stand
/// between the two (`rider::join`): the move's place counts.
fn move_of(rows: &Rows<'_>, mark: usize) -> Option<usize> {
    let slot = |ev: &Event| ev.a as u16;
    let me = slot(rows.rows().get(mark)?);
    (rows.rows().iter().take(mark))
        .rposition(|r| r.event_kind() == Some(K::ZoneMove) && slot(r) == me)
}

/// The row of the move whose object has the first choice open that is asked after the orders of its player;
/// `None` too when the batch is about that object alone, as nobody is behind it.
fn later_choice(rows: &Rows<'_>) -> Option<usize> {
    use crate::act::entering::chosen::{ahead_pending, pending};
    let slot = |ev: &Event| ev.a as u16;
    let all = rows.rows();
    let mark = all.iter().position(|r| pending(r) && !ahead_pending(r))?;
    let me = all.get(mark).map(slot);
    // Engine point (CR 101.4, wrong): the players behind order their rows first.
    if all.iter().all(|r| Some(slot(r)) == me)
        || gx_state::mutant::on("plain-choice-after-later-orders")
    {
        return None;
    }
    Some(move_of(rows, mark).unwrap_or(mark))
}

/// The first of the `n` rows, ranked by `rank`, of a player behind the one of row `i`.
fn behind(rank: &[u8], i: usize, n: usize) -> Option<usize> {
    let whose = rank.get(i)?;
    (i + 1..n).find(|&k| rank.get(k).is_some_and(|r| r > whose))
}

/// [`rank_rows`] on fresh characteristics.
fn turn_ranks<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &Rows<'_>,
    rank: &mut [u8],
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, gx_view::derive::ViewId::Chars)
        .map_err(ReplError::Derive)?;
    rank_rows(g, &d.view(), rows, rank).map(|_| ())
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
    // Most batches are small: they do not clear a rank for each of `MAX_ROWS`.
    let (mut few, mut many) = ([0u8; 64], None);
    let rank: &mut [u8] = match rows.n {
        0..=64 => &mut few,
        _ => many.insert([0u8; MAX_ROWS]),
    };
    let (sorted, stamped) = rank_rows(g, &ch, rows, rank)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::act::entering::{changed, chosen};
    use gx_state::event::emit::kind_of;

    /// Every kind of row right after every kind of row: which ones go with the row before them.
    #[test]
    fn the_rows_that_belong_to_the_one_before_are_these() {
        let question = chosen::mark_row(1, 2, crate::chosen::REVEAL_LINK);
        let mut seen = [0u32; 3];
        for ev in (0..=u8::MAX).filter_map(kind_of).map(|k| Event::new(k, 1)) {
            let effect = changed::row(ev, (0, 0));
            for (n, before, ev) in [(0, question, ev), (1, Event::new(K::ZoneMove, 1), effect)] {
                let want = match ev.event_kind() {
                    Some(K::Reveal) => n == 0,
                    Some(K::CeAdd) => n == 1,
                    _ => false,
                };
                assert_eq!(belongs(&before, &ev), want, "{:?}", ev.event_kind());
                seen[n] += u32::from(want);
            }
            seen[2] += 1;
        }
        assert_eq!((seen[0], seen[1]), (1, 1));
        assert!(seen[2] > 40, "{} kinds", seen[2]);
    }
}
