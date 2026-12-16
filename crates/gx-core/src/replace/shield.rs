//! Prevention shields in a batch (CR 615.7, 615.8; 07 "Shields"): the amount
//! left, a "next time" shield's source, a use, and the contest of two sources
//! for one shield that its affected player decides.

use super::{
    Chosen, DECLINE, Event, K, NIL, Reads, ReplEntry, ReplError, ReplIndex, Rows, SHIELD_ALL, View,
    amount, flags, probe, repl_index, result, source, with_amount,
};
use gx_state::event::EmitStore;
use gx_state::event::emit::{DEALT_UNPREVENTABLE, SHIELD_WORDS, shield_flag, shield_to_words};
use gx_state::store::d07_replacement::Shield;
use gx_view::derive::Source;

/// Runs `rewrite` for entry `e` on row `at`, and for a one-shot
/// (`NextOccurrence`) redirect shield (`remaining != SHIELD_ALL`) stages
/// `ShieldEnd` so the shield ends on its first application (CR 614.1, 614.3,
/// 614.5).
pub(super) fn rewrite_entry<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    let finite = repl_index::routine::form(e.routine) == repl_index::routine::REDIRECT
        && e.shield != NIL
        && shield_left(g, e, rows.rows()).is_some_and(|l| l != SHIELD_ALL);
    if finite && gx_state::mutant::on("leave-exile-next-ignored") {
        return Ok(0);
    }
    let bit = super::rewrite(g, ch, rows, at, e.routine)?;
    if finite && let Some(ev) = rows.ev.get(at) {
        rows.insert_child(
            at,
            Event::new(K::ShieldEnd, ev.batch).with_c(u32::from(e.shield)),
        )?;
    }
    Ok(bit)
}

/// Whether `ev` is damage that can't be prevented (CR 615.12): a
/// `DamageDealt` row carrying [`DEALT_UNPREVENTABLE`].
pub(super) fn unpreventable(ev: Option<&Event>) -> bool {
    ev.is_some_and(|r| {
        r.event_kind() == Some(K::DamageDealt)
            && r.flags() & DEALT_UNPREVENTABLE != 0
            && !gx_state::mutant::on("unpreventable-prevented")
    })
}

/// The amount `ShieldUse` rows already staged in `rows` take from shield
/// row `k` (CR 615.7: one shield spread over a batch).
fn staged_use(rows: &[Event], k: u16) -> u32 {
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
    if rows
        .iter()
        .any(|r| r.event_kind() == Some(K::ShieldEnd) && r.c() == u32::from(e.shield))
    {
        return Some(0);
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
pub(super) fn shield_serves<G: Source + ?Sized>(
    g: &G,
    e: &ReplEntry,
    staged: &[Event],
    ev: &Event,
) -> bool {
    if shield_left(g, e, staged) == Some(0) {
        return false;
    }
    if !shield_once(g, e) {
        return true;
    }
    let src = source(ev);
    staged
        .iter()
        .filter(|r| r.event_kind() == Some(K::ShieldUse) && r.c() == u32::from(e.shield))
        .all(|r| Some(r.a) == src)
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

/// Split and decline bounds for a contested prevention shield on row `at` (CR 615.7).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct ShieldChoice {
    /// Whether `DECLINE` (0 prevented on row `at`) is legal: always true for a
    /// contested `ONCE` shield; for a finite non-`ONCE` shield, true only when
    /// later applicable damage can absorb the entire remaining shield (`later_total >= left`).
    pub(crate) can_decline: bool,
    /// Mandatory inclusive split bounds `(min_a, max_a)` (`1 <= min_a <= max_a <= 255`)
    /// when the shield is a finite non-`ONCE` shield whose `max_a` fits in `u8`.
    /// `None` for `ONCE` shields or when `max_a == 0 || max_a > u8::MAX` (greedy fallback).
    pub(crate) split: Option<(u8, u8)>,
}

/// Contested-shield split and decline bounds for entry `i` on row `at`
/// (CR 615.7; 07 "Shields"). Returns `None` when entry `i` is not a
/// contested prevention shield on row `at`.
pub(crate) fn shield_choice<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rows: &Rows<'_>,
    at: usize,
    i: usize,
) -> Option<ShieldChoice> {
    let e = idx.entry(i);
    let left = shield_left(reads.g, &e, rows.rows())?;
    let once = shield_once(reads.g, &e);
    if left == 0 || (left == SHIELD_ALL && !once) {
        return None;
    }
    let ev = rows.rows().get(at)?;
    if unpreventable(Some(ev)) {
        return None;
    }
    let (src, here) = (source(ev), amount(ev));
    let mut other_source = false;
    let mut later_total = 0u32;
    for (j, r) in rows.rows().iter().enumerate().skip(at + 1) {
        if r.event_kind() != Some(K::DamageDealt)
            || (once && source(r) == src)
            || unpreventable(Some(r))
        {
            continue;
        }
        let c = probe(
            reads.g,
            reads.prog,
            idx,
            ch,
            r,
            &rows.applied_of(j),
            rows.rows(),
        );
        if !repl_index::has(&c, i) {
            continue;
        }
        if once {
            return Some(ShieldChoice {
                can_decline: true,
                split: None,
            });
        }
        other_source |= source(r) != src;
        later_total = later_total.saturating_add(amount(r));
    }
    if !other_source || here.saturating_add(later_total) <= u32::from(left) {
        return None;
    }
    let min_floor = u32::from(left).saturating_sub(later_total);
    let max_a = here.min(u32::from(left));
    let split =
        (max_a > 0 && max_a <= u32::from(u8::MAX)).then_some((min_floor.max(1) as u8, max_a as u8));
    // Neither a decline nor a split is legal: the one action left is the
    // greedy apply, so there is no choice to pose (CR 615.7).
    if min_floor > 0 && split.is_none() {
        return None;
    }
    Some(ShieldChoice {
        can_decline: min_floor == 0,
        split,
    })
}

/// Whether shield entry `i`, a candidate of row `at`, is contested by a row
/// of another source later in the batch (CR 615.7): the shield's affected
/// player then chooses how the shield applies.
pub(crate) fn shield_contested<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rows: &Rows<'_>,
    at: usize,
    i: usize,
) -> bool {
    shield_choice(reads, idx, ch, rows, at, i).is_some()
}

/// Whether decider answer `c` for candidate entry `i` on row `at` satisfies
/// optional-decline and contested-shield split/floor rules (CR 614.1, 615.7).
pub(crate) fn shield_answer_ok<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rows: &Rows<'_>,
    at: usize,
    i: usize,
    c: Chosen,
) -> bool {
    if c.entry & DECLINE != 0 {
        return c.amount == 0
            && (idx.entry(i).flags() & flags::OPTIONAL != 0
                || shield_choice(reads, idx, ch, rows, at, i).is_some_and(|s| s.can_decline));
    }
    match shield_choice(reads, idx, ch, rows, at, i).and_then(|s| s.split) {
        Some((lo, hi)) => c.amount >= lo && c.amount <= hi,
        None => c.amount == 0,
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
