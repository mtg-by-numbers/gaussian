//! Prevention shields in a batch (CR 615.7, 615.8; 07 "Shields"): the amount
//! left, a "next time" shield's source, a use, and the contest of two sources
//! for one shield that its affected player decides.

use super::{
    Apply, Bits, Chosen, Contest, DECLINE, Event, K, NIL, Reads, ReplEntry, ReplError, ReplIndex,
    Rows, SHIELD_ALL, View, amount, flags, narrow, probe, repl_index, result, routine, source,
    with_amount,
};
use gx_state::event::EmitStore;
use gx_state::event::emit::{DEALT_UNPREVENTABLE, SHIELD_WORDS, shield_flag, shield_to_words};
use gx_state::store::d07_replacement::Shield;
use gx_view::ce::part::Program;
use gx_view::derive::Source;

/// Whether `ev` is damage that can't be prevented (CR 615.12): a
/// `DamageDealt` row carrying [`DEALT_UNPREVENTABLE`].
pub(super) fn unpreventable(ev: Option<&Event>) -> bool {
    ev.is_some_and(|r| {
        r.event_kind() == Some(K::DamageDealt)
            && r.flags() & DEALT_UNPREVENTABLE != 0
            && !gx_state::mutant::on("unpreventable-prevented")
    })
}

/// Damage row `ev` as damage that can't be prevented.
pub(super) fn made_unpreventable(ev: &Event) -> Event {
    ev.with_flags(ev.flags() | DEALT_UNPREVENTABLE)
}

/// Whether entry `e` says that damage can't be prevented (CR 615.12).
pub(super) fn not_prevented(e: &ReplEntry) -> bool {
    e.routine == routine::code(routine::NONE, routine::NOT_PREVENTED)
}

/// Whether an entry of `set` says that damage can't be prevented.
pub(super) fn says_so(idx: &ReplIndex<'_>, set: &Bits) -> bool {
    // Engine point (CR 615.7, 615.12): wrong, a later row is held for damage a shield can prevent.
    if !idx.has_cant(K::DamageDealt)
        || gx_state::mutant::on("shield-kept-for-damage-it-cant-prevent")
    {
        return false;
    }
    let mut m = *set;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if not_prevented(&idx.entry(i)) {
            return true;
        }
    }
    false
}

/// The entry that says that the damage of row `ev` can't be prevented, where one does: it is applied
/// before anything prevents it, protection included, and asks nobody (CR 615.12, 702.16e).
#[cold]
#[inline(never)]
pub(super) fn settles<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    (ev, applied, staged): (&Event, &Bits, &[Event]),
) -> Option<usize> {
    // Engine point (CR 615.12): wrong, what is always there comes first.
    if unpreventable(Some(ev)) || gx_state::mutant::on("protection-before-cant-be-prevented") {
        return None;
    }
    let (first, cant) = narrow(idx, &probe(g, prog, idx, ch, ev, applied, staged));
    repl_index::first(&first).filter(|_| cant)
}

/// The amount `ShieldUse` rows already staged in `rows` take from shield
/// row `k` (CR 615.7: one shield spread over a batch).
pub(super) fn staged_use(rows: &[Event], k: u16) -> u32 {
    rows.iter()
        .filter(|r| r.event_kind() == Some(K::ShieldUse) && r.c() == u32::from(k))
        .map(|r| r.b)
        .sum()
}

/// The shield row's remaining amount for entry `e`, less what the batch's
/// staged uses already took, if it has a shield. `SHIELD_ALL` stays all.
pub(super) fn shield_left<G: Source + ?Sized>(g: &G, e: &ReplEntry, rows: &[Event]) -> Option<u16> {
    if e.shield == NIL {
        return None;
    }
    let r = g
        .facts()
        .shields
        .get(e.shield as usize)
        .map_or(0, |s| s.remaining);
    if r == SHIELD_ALL {
        return Some(r);
    }
    let used = u16::try_from(staged_use(rows, e.shield)).unwrap_or(u16::MAX);
    Some(r.saturating_sub(used))
}

/// Whether shield entry `e` is a "next time" shield ([`shield_flag::ONCE`]).
pub(super) fn shield_once<G: Source + ?Sized>(g: &G, e: &ReplEntry) -> bool {
    e.shield != NIL
        && g.facts()
            .shields
            .get(e.shield as usize)
            .is_some_and(|s| s.flags & shield_flag::ONCE != 0)
}

/// Whether shield entry `e` may serve row `ev` now: it has something left,
/// and a "next time" shield serves only the source event that used it first
/// (CR 615.8): every row of that source goes on being served before it
/// ends, rows of another source are not (07 "Shields"). Not a shield: true.
// Asked of every candidate of every row: only a shield's costs a call.
#[inline(always)]
pub(super) fn shield_serves<G: Source + ?Sized>(
    g: &G,
    e: &ReplEntry,
    staged: &[Event],
    ev: &Event,
) -> bool {
    e.shield == NIL || serves(g, e, staged, ev)
}

/// [`shield_serves`] for an entry with a shield.
#[inline(never)]
fn serves<G: Source + ?Sized>(g: &G, e: &ReplEntry, staged: &[Event], ev: &Event) -> bool {
    if shield_left(g, e, staged) == Some(0) {
        return false;
    }
    if !shield_once(g, e) {
        return true;
    }
    let src = source(ev);
    let one_only = gx_state::mutant::on("made-next-enter-one-only");
    staged
        .iter()
        .filter(|r| r.event_kind() == Some(K::ShieldUse) && r.c() == u32::from(e.shield))
        .all(|r| {
            if ev.event_kind() == Some(K::ZoneMove) && !one_only {
                r.batch == ev.batch
            } else {
                Some(r.a) == src
            }
        })
}

/// Engine point `prevented-damage-triggers` (CR 120.8, 603.2g; wrong): fully
/// prevented damage stays a zero-damage occurrence that damage triggers hear.
/// One site for the three places that drop or ignore it (`use_shield`,
/// `replace::advance`, `trigger::dmgtrig::matches`). Debug builds only.
#[inline(always)]
pub(crate) fn zero_damage_stays() -> bool {
    gx_state::mutant::on("prevented-damage-triggers")
}

/// A shield's use on row `at` (CR 615.7, 07 "Shields"): prevents
/// `min(chosen_amount, amount, left)` when `chosen_amount != 0` (a contested
/// finite shield split), otherwise `min(amount, left)`, and stages a
/// `ShieldUse` (its `a` the damage source) with the amount used, in place of a
/// fully prevented row or right after a reduced one. A "next time" shield ends
/// at its first use (CR 615.8), so a later row of the same source adds to that
/// one `ShieldUse` row instead of staging a second use of a shield that is gone
/// by then.
pub(super) fn use_shield<G: Source + ?Sized>(
    g: &G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
    chosen_amount: u8,
) -> Result<u8, ReplError> {
    use_shield_as(g, rows, at, e, chosen_amount, false)
}

/// Whether prevention `e` leaves damage row `ev` as it is (CR 609.7b): half of 1, rounded down, or
/// all but more than is dealt. One whose text follows it says no amount, so it is no such one.
#[inline(always)]
pub(super) fn prevents_none(e: &ReplEntry, ev: &Event) -> bool {
    // Engine point (CR 609.7b): wrong, it is used up all the same.
    ev.event_kind() == Some(K::DamageDealt)
        && routine::form(e.routine) == routine::PREVENT
        && !gx_state::mutant::on("next-time-ends-with-none-prevented")
        && super::values::amount_after(K::DamageDealt, e.routine, amount(ev)) == Some(amount(ev))
}

/// Stages the use of a made row "the next time" that changed damage or draw row `at`, or replaced it by a text, without
/// spending an amount: it ends with that draw, or that damage, all of one source's at once (CR
/// 614.1a). `gone` is the row itself when it is no longer there: all of its damage was prevented.
#[inline(always)]
pub(super) fn end_once<G: Source + ?Sized>(
    g: &G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
    gone: Option<Event>,
) -> Result<(), ReplError> {
    // Engine point (CR 614.1a, wrong): the row stays after its first use.
    if e.shield == NIL || gx_state::mutant::on("made-next-time-stays") {
        return Ok(());
    }
    ended(g, rows, at, e, gone)
}

#[cold]
#[inline(never)]
fn ended<G: Source + ?Sized>(
    g: &G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
    gone: Option<Event>,
) -> Result<(), ReplError> {
    let Some(ev) = gone.or_else(|| rows.ev.get(at).copied()) else {
        return Ok(());
    };
    let once = match ev.event_kind() {
        Some(K::DamageDealt | K::Draw | K::ZoneMove) => true,
        // A loss replaced by a text ends nothing by itself (CR 614.6).
        Some(K::SeatLeaves) => super::body::is_body(e.routine),
        _ => false,
    };
    let staged = |r: &Event| r.event_kind() == Some(K::ShieldUse) && r.c() == u32::from(e.shield);
    if !once || !shield_once(g, e) || rows.rows().iter().any(staged) {
        return Ok(());
    }
    let row = Event::new(K::ShieldUse, ev.batch)
        .with_a(source(&ev).unwrap_or(0))
        .with_c(u32::from(e.shield))
        .with_b(1);
    if gone.is_some() {
        rows.insert_row(at, row, super::EMPTY)
    } else {
        rows.insert_child(at, row)
    }
}

/// The amount shield entry `e` takes from row `at` (CR 615.7). A redirect
/// shield takes unpreventable damage too: it prevents nothing (CR 614.9, 615.12).
pub(super) fn shield_used<G: Source + ?Sized>(
    g: &G,
    rows: &Rows<'_>,
    at: usize,
    e: &ReplEntry,
    chosen_amount: u8,
    redirect: bool,
) -> u32 {
    let Some(ev) = rows.ev.get(at) else {
        return 0;
    };
    let left = shield_left(g, e, rows.rows()).unwrap_or(0);
    let n = amount(ev);
    // CR 615.12: unpreventable damage uses none of the shield, but the
    // shield's use is still staged once, so what rides on it still happens.
    if unpreventable(Some(ev)) && !redirect {
        0
    } else if chosen_amount != 0 {
        u32::from(chosen_amount).min(n).min(u32::from(left))
    } else if left == SHIELD_ALL {
        n
    } else {
        n.min(u32::from(left))
    }
}

/// [`use_shield`], for a redirect shield when `redirect` is set.
pub(super) fn use_shield_as<G: Source + ?Sized>(
    g: &G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
    chosen_amount: u8,
    redirect: bool,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let n = amount(&ev);
    let used = shield_used(g, rows, at, e, chosen_amount, redirect);
    // CR 615.12, 615.8: a "next time" shield ends when it has prevented an instance of damage. Damage
    // that can't be prevented leaves it there, so no use is staged: any use ends it.
    // Engine point (CR 615.12): wrong, that damage uses it up.
    if used == 0
        && !redirect
        && unpreventable(Some(&ev))
        && shield_once(g, e)
        && !gx_state::mutant::on("unpreventable-ends-next-time-shield")
    {
        return Ok(0);
    }
    let first = if shield_once(g, e) {
        rows.rows()
            .iter()
            .position(|r| r.event_kind() == Some(K::ShieldUse) && r.c() == u32::from(e.shield))
    } else {
        None
    };
    if let Some(f) = first {
        if let Some(r) = rows.ev.get_mut(f) {
            r.b = r.b.saturating_add(used);
        }
        if used >= n {
            rows.remove(at);
        } else if let Some(r) = rows.ev.get_mut(at) {
            *r = with_amount(&ev, n - used);
        }
        return Ok(result::PREVENTED);
    }
    let shield_use = Event::new(K::ShieldUse, ev.batch)
        .with_a(source(&ev).unwrap_or(0))
        .with_c(u32::from(e.shield))
        .with_b(used);
    if used >= n && zero_damage_stays() {
        // Engine point (CR 603.2g, wrong): the fully prevented damage stays as
        // a zero-damage occurrence beside the shield's use.
        if let Some(r) = rows.ev.get_mut(at) {
            *r = with_amount(&ev, 0);
        }
        rows.insert_child(at, shield_use)?;
    } else if used >= n {
        if let Some(r) = rows.ev.get_mut(at) {
            *r = shield_use;
        }
    } else {
        if let Some(r) = rows.ev.get_mut(at) {
            *r = with_amount(&ev, n - used);
        }
        rows.insert_child(at, shield_use)?;
    }
    Ok(result::PREVENTED)
}

/// What candidate entry `i` may do on row `at` (CR 614.1, 615.7, 616.1): apply
/// or not, for which amounts, and whether it can be declined. `contest` is the
/// row's ([`Contest::weigh`]), `None` when there are no shields to weigh.
pub(crate) fn offered<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &Rows<'_>,
    at: usize,
    contest: Option<&Contest>,
    i: usize,
) -> (Apply, bool) {
    let e = idx.entry(i);
    let optional = e.flags() & flags::OPTIONAL != 0;
    if let Some(c) = contest {
        let o = c.offer(idx, i, &e);
        return (o.apply, optional || o.decline);
    }
    // CR 616.1, 702.16e: declining a prevention that is ordered against
    // protection is protection first.
    let decline = optional
        || (super::protection::matters(reads.g, &e)
            && super::protection::contests(reads.g, reads.prog, ch, rows.rows(), at));
    (Apply::Full, decline)
}

/// Whether decider answer `c` for entry `i`, one of the candidates `sub` of row
/// `at`, is one the row offers ([`offered`]).
pub(crate) fn shield_answer_ok<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rows: &Rows<'_>,
    (at, sub): (usize, &super::Bits),
    i: usize,
    c: Chosen,
) -> bool {
    // Only damage is weighed or ordered against protection.
    if rows.rows().get(at).and_then(Event::event_kind) != Some(K::DamageDealt) {
        let optional = c.entry & DECLINE == 0 || idx.entry(i).flags() & flags::OPTIONAL != 0;
        return c.amount == 0 && optional;
    }
    let contest = Contest::weigh(reads, idx, ch, rows, at, sub);
    let (apply, decline) = offered(reads, (idx, ch), rows, at, contest.as_ref(), i);
    if c.entry & DECLINE != 0 {
        return c.amount == 0 && decline;
    }
    match apply {
        Apply::No => false,
        Apply::Full => c.amount == 0,
        Apply::Split(lo, hi) => (lo..=hi).contains(&c.amount),
        Apply::Parts(lo, hi) => c.amount == 0 || (lo..=hi).contains(&c.amount),
    }
}

/// Builds a `ShieldAdd` event for `shield` in the lowest free row of `g`'s
/// shield pool (CR 615.1a, 615.7; 07 "Shields"), staging its 8 little-endian
/// words into `words[at..at + SHIELD_WORDS]`. Returns `None` when the shield
/// pool is full or `words[at..]` cannot hold `SHIELD_WORDS` words. The row is
/// written as the caller built it: it sets the `expires` nibble
/// ([`gx_state::event::emit::shield_dur`]) to pick the point that ends it, and
/// a row built without one holds 0, the end-of-turn code.
pub fn add_event<G: Source + ?Sized>(
    g: &G,
    shield: &Shield,
    words: &mut [u16],
    at: usize,
    batch: u16,
) -> Option<Event> {
    let f = g.facts();
    let row = f.shields_free.iter().enumerate().find_map(|(wi, &w)| {
        if w == 0 {
            return None;
        }
        let k = wi * 32 + w.trailing_zeros() as usize;
        (k < f.shields.len()).then_some(k)
    })?;
    let end = at.checked_add(SHIELD_WORDS)?;
    let dst = words.get_mut(at..end)?;
    if !shield_to_words(shield, dst) {
        return None;
    }
    Some(
        Event::new(K::ShieldAdd, batch)
            .with_a(at as u32)
            .with_c(row as u32),
    )
}

/// Drops row `at` for a `ONCE` drop shield row (such as a one-shot step skip,
/// CR 614.10), replacing the event in place with `ShieldUse` so the shield row
/// is freed when the batch emits.
#[cold]
#[inline(never)]
pub(super) fn drop_once<G: Source + ?Sized>(
    g: &G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let shield_src = g
        .facts()
        .shields
        .get(usize::from(e.shield))
        .map_or(0, |s| s.source);
    if let Some(r) = rows.ev.get_mut(at) {
        *r = Event::new(K::ShieldUse, ev.batch)
            .with_a(shield_src)
            .with_c(u32::from(e.shield))
            .with_b(1);
    }
    Ok(result::SKIPPED)
}
