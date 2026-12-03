//! Prevention shields in a batch (CR 615.7, 615.8; 07 "Shields"): the amount
//! left, a "next time" shield's source, a use, and the contest of two sources
//! for one shield that its affected player decides.

use super::{
    Event, K, NIL, ReplEntry, ReplError, ReplIndex, Rows, SHIELD_ALL, View, amount, probe,
    repl_index, result, source, with_amount,
};
use gx_state::event::EmitStore;
use gx_state::event::emit::{SHIELD_WORDS, shield_flag, shield_to_words};
use gx_state::store::d07_replacement::Shield;
use gx_view::derive::Source;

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
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let left = shield_left(g, e, rows.rows()).unwrap_or(0);
    let n = amount(&ev);
    let used = if chosen_amount != 0 {
        u32::from(chosen_amount).min(n).min(u32::from(left))
    } else if left == SHIELD_ALL {
        n
    } else {
        n.min(u32::from(left))
    };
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
    if used >= n {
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

/// Whether shield entry `i`, a candidate of row `at`, is contested by a row
/// of another source later in the batch (CR 615.7): the shield's affected
/// player then chooses which source it serves first. A "prevent all" shield
/// that is not "next time" serves every row, and a shield with enough left
/// for both rows has nothing to choose. An answer that declines the entry
/// leaves it to the later row.
pub(crate) fn shield_contested<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rows: &Rows<'_>,
    at: usize,
    i: usize,
) -> bool {
    let e = idx.entry(i);
    let Some(left) = shield_left(g, &e, rows.rows()) else {
        return false;
    };
    let once = shield_once(g, &e);
    if left == SHIELD_ALL && !once {
        return false;
    }
    let Some(ev) = rows.ev.get(at).copied() else {
        return false;
    };
    let (src, here) = (source(&ev), amount(&ev));
    for j in at + 1..rows.n {
        let Some(r) = rows.ev.get(j).copied() else {
            break;
        };
        if r.event_kind() != Some(K::DamageDealt) || source(&r) == src {
            continue;
        }
        if !once && u32::from(left) >= here.saturating_add(amount(&r)) {
            continue;
        }
        let c = probe(g, idx, ch, &r, &rows.applied_of(j), rows.rows());
        if repl_index::has(&c, i) {
            return true;
        }
    }
    false
}

/// For a contested finite (non-"next time", non-`SHIELD_ALL`) shield entry `i`
/// on row `at`, returns `Some(m)` where `m = min(left, row_amount)` when
/// `1 <= m <= 255` (the amount codes `1..=m` fit in bits 16..23 of a `CHOOSE`
/// operand, CR 615.7). Returns `None` for non-shields, "all" shields, "next
/// time" (`ONCE`) shields, uncontested shields, or when `m == 0` or `m > 255`
/// (the 8-bit limit: greedy fallback).
pub(crate) fn shield_split_max<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rows: &Rows<'_>,
    at: usize,
    i: usize,
) -> Option<u8> {
    let e = idx.entry(i);
    let left = shield_left(g, &e, rows.rows())?;
    if left == SHIELD_ALL || shield_once(g, &e) {
        return None;
    }
    if !shield_contested(g, idx, ch, rows, at, i) {
        return None;
    }
    let ev = rows.ev.get(at)?;
    let m = amount(ev).min(u32::from(left));
    if m == 0 || m > u32::from(u8::MAX) {
        return None;
    }
    Some(m as u8)
}

/// Builds a `ShieldAdd` event for `shield` in the lowest free row of `g`'s
/// shield pool (CR 615.1a, 615.7; 07 "Shields"), staging its 8 little-endian
/// words into `words[at..at + SHIELD_WORDS]`. Returns `None` when the shield
/// pool is full or `words[at..]` cannot hold `SHIELD_WORDS` words.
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
