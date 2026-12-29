//! `gx-core::control::replace::stage`: the payload rows of a `Replace` frame.
//!
//! Design: [07-replacement.md](../../../../../docs/hld/07-replacement.md)
//! ("Data", "Replace frame step"),
//! [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! A staged batch's rows index payload words in `Scratch`'s staging: a
//! `Shuffle`'s order, a `ShieldAdd` record, a `LibraryOrder` header and its
//! slot ids, a `LibraryRandomBottom`'s count and slot ids, a `CeAdd` record
//! and its locked set. [`put_rows`] copies each
//! row's words into the frame and rebases the row's operand there, so nothing
//! waits in `Scratch` across a choice ([D2, D4]); [`payload_need`] counts the
//! words it will write, so [`super::suspend_step`] sizes the frame on what it
//! will hold rather than on the staging slice a batch may alias.

use gx_state::event::emit::{PATCH_WORDS, RECORD_WORDS, SHIELD_WORDS, ce_scope, record_from_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone;

use super::{MAX_PAY, StepError, put, stall};
use crate::act::entering::{changed, made_ref_in};
use crate::replace::Rows;

/// The `c` of a `Shuffle` row whose order was not staged (a `Rng` shuffle
/// folds its own): past any payload, so `emit` finds none.
const NO_ORDER: u32 = 0x00ff_ffff;

/// The library size of the seat a `Shuffle` row names: its order's length.
fn library_len<G: EmitStore>(g: &mut G, ev: &Event) -> usize {
    let r = g.regions();
    let seat = ev.seat() as usize;
    if seat >= r.n {
        return 0;
    }
    zone::header_of(r.index, zone::library(seat))
        .and_then(|h| r.zones.get(h))
        .map_or(0, |z| z.len as usize)
}

/// The payload words row `ev` indexes in the batch staging `payload`: a
/// `Shuffle`'s order, a `ShieldAdd` record, a `LibraryOrder` header and slot
/// ids, or a `CeAdd` record and its locked set. `None` is a row that indexes
/// none (a `Shuffle` whose order was not staged); a `ShieldAdd`,
/// `LibraryOrder` or `CeAdd` whose words are not in `payload` is a malformed
/// batch (D4). Every end offset is checked, so no operand wraps.
fn row_payload<'a, G: EmitStore>(
    g: &mut G,
    ev: &Event,
    payload: &'a [u16],
) -> Result<Option<&'a [u16]>, StepError> {
    let at = ev.a as usize;
    let c = ev.c() as usize;
    match ev.event_kind() {
        Some(K::Shuffle) => {
            let len = library_len(g, ev);
            Ok(c.checked_add(len).and_then(|end| payload.get(c..end)))
        }
        Some(K::ShieldAdd) => at
            .checked_add(SHIELD_WORDS)
            .and_then(|end| payload.get(at..end))
            .map(Some)
            .ok_or(StepError::Derive),
        Some(K::PatchAdd) => at
            .checked_add(PATCH_WORDS)
            .and_then(|end| payload.get(at..end))
            .map(Some)
            .ok_or(StepError::Derive),
        // The header word holds the listed-card count in its low byte
        // (`library_order::order_head`); the slot ids follow it.
        Some(K::LibraryOrder) => {
            let head = *payload.get(c).ok_or(StepError::Derive)?;
            let len = 1 + usize::from(head & 0xff);
            c.checked_add(len)
                .and_then(|end| payload.get(c..end))
                .map(Some)
                .ok_or(StepError::Derive)
        }
        // The count word is the whole word (`library_order::fold_library_random_bottom`).
        Some(K::LibraryRandomBottom) => {
            let count = *payload.get(c).ok_or(StepError::Derive)?;
            c.checked_add(1 + usize::from(count))
                .and_then(|end| payload.get(c..end))
                .map(Some)
                .ok_or(StepError::Derive)
        }
        Some(K::CeAdd) if changed::is_made(ev) => Ok(None),
        Some(K::CeAdd) => {
            let rec = payload
                .get(at..)
                .and_then(record_from_words)
                .ok_or(StepError::Derive)?;
            // A locked-set scope stages the set's S/32 u32 words as 2 per u32.
            let set = if ce_scope::set(rec.scope).is_some() {
                g.regions().slots.len() / 16
            } else {
                0
            };
            at.checked_add(RECORD_WORDS + set)
                .and_then(|end| payload.get(at..end))
                .map(Some)
                .ok_or(StepError::Derive)
        }
        _ => Ok(None),
    }
}

const PAYLOAD_LO: u128 = (1 << K::Shuffle as u8)
    | (1 << K::LibraryOrder as u8)
    | (1 << K::CeAdd as u8)
    | (1 << K::ShieldAdd as u8)
    | (1 << K::LibraryRandomBottom as u8);

fn entering_tpl(slots: &[Slot], mv: &Event, w: &[u16]) -> Option<CeRecord> {
    let rec = record_from_words(w)?;
    (rec.scope == made_ref_in(slots, mv, usize::from(ObjRef::from_u32(mv.a).slot)))
        .then_some(CeRecord { scope: 0, ..rec })
}

#[cold]
fn shared_with(slots: &[Slot], rows: &[Event], pay: &[u16], i: usize, w: &[u16]) -> Option<usize> {
    let head = rows.get(..i)?;
    let mv = head.iter().rev().find(|r| r.kind == K::ZoneMove as u8)?;
    let tpl = entering_tpl(slots, mv, w)?;
    let mut last_mv = None;
    for (j, prev) in head.iter().enumerate() {
        if prev.kind == K::ZoneMove as u8 {
            last_mv = Some(prev);
        } else if prev.kind == K::CeAdd as u8 && changed::is(prev) && !changed::is_made(prev) {
            let a = prev.a as usize;
            let pw = a.checked_add(RECORD_WORDS).and_then(|e| pay.get(a..e));
            if let Some((pmv, pw)) = last_mv.zip(pw)
                && entering_tpl(slots, pmv, pw) == Some(tpl)
            {
                return Some(j);
            }
        }
    }
    None
}

/// Writes every row into `body` at `rows_at`, each row's payload words (see
/// [`row_payload`]) copied from `payload` to `pay_at` and the row's operand
/// (`c` of a `Shuffle`/`LibraryOrder`, `a` of a `ShieldAdd`/`CeAdd`) rebased
/// there (D2, D4: nothing waits in `Scratch`). Returns the payload words
/// written.
pub(super) fn put_rows<G: EmitStore>(
    g: &mut G,
    body: &mut [u8],
    rows: &Rows<'_>,
    payload: &[u16],
    at: (usize, usize),
) -> Result<usize, StepError> {
    let (rows_at, pay_at) = at;
    let mut p = 0;
    for (i, ev) in rows.rows().iter().enumerate() {
        let mut ev = *ev;
        let words =
            ev.kind == K::PatchAdd as u8 || ev.kind < 128 && (PAYLOAD_LO >> ev.kind) & 1 != 0;
        if !words || changed::is_made(&ev) {
            put(body, rows_at + 16 * i, &ev.to_bytes());
            continue;
        }
        match ev.event_kind() {
            Some(K::Shuffle) => {
                ev = match row_payload(g, &ev, payload)? {
                    Some(order) => {
                        put_pay(body, pay_at, p, order)?;
                        let e = ev.with_c(p as u32);
                        p += order.len();
                        e
                    }
                    None => ev.with_c(NO_ORDER),
                };
            }
            Some(K::ShieldAdd) | Some(K::CeAdd) | Some(K::PatchAdd) => {
                let words = row_payload(g, &ev, payload)?.ok_or(StepError::Derive)?;
                let shared = (ev.kind == K::CeAdd as u8 && changed::is(&ev))
                    .then(|| shared_with(g.regions().slots, rows.rows(), payload, i, words))
                    .flatten();
                if let Some(j) = shared {
                    let s = body
                        .get(rows_at + 16 * j..rows_at + 16 * j + 16)
                        .and_then(|b| b.try_into().ok())
                        .ok_or(StepError::Derive)?;
                    ev = ev.with_a(Event::from_bytes(s).a);
                } else {
                    put_pay(body, pay_at, p, words)?;
                    ev = ev.with_a(p as u32);
                    p += words.len();
                }
            }
            Some(K::LibraryOrder | K::LibraryRandomBottom) => {
                let words = row_payload(g, &ev, payload)?.ok_or(StepError::Derive)?;
                put_pay(body, pay_at, p, words)?;
                ev = ev.with_c(p as u32);
                p += words.len();
            }
            _ => {}
        }
        put(body, rows_at + 16 * i, &ev.to_bytes());
    }
    Ok(p)
}

/// The payload words [`put_rows`] will write for `rows`: one copy per row, so
/// rows that alias one staging slice hold one copy each. Sizing the frame on
/// `payload.len()` instead undercounts a batch that aliases (a `ShieldAdd`
/// whose record several rows name) and would pick the small tier.
pub(super) fn payload_need<G: EmitStore>(
    g: &mut G,
    rows: &Rows<'_>,
    payload: &[u16],
) -> Result<usize, StepError> {
    // An empty slice holds no words for any row, so the frame holds none (a
    // row that needs one is refused by `put_rows`): a batch that staged no
    // payload pays nothing for this count.
    if payload.is_empty() {
        return Ok(0);
    }
    let mut n: usize = 0;
    for ev in rows.rows() {
        n = n.saturating_add(row_payload(g, ev, payload)?.map_or(0, |w| w.len()));
    }
    Ok(n)
}

/// Copies `words` into the frame payload at `pay_at` after the `p` words
/// already there; past [`MAX_PAY`] is a counted stall.
fn put_pay(body: &mut [u8], pay_at: usize, p: usize, words: &[u16]) -> Result<(), StepError> {
    let end = p.checked_add(words.len()).ok_or(StepError::Derive)?;
    if end > MAX_PAY {
        return Err(stall(end, MAX_PAY));
    }
    for (j, w) in words.iter().enumerate() {
        put(body, pay_at + 2 * (p + j), &w.to_le_bytes());
    }
    Ok(())
}
