//! The counters an object had as it left, and what it fought, sent with the triggers its leaving
//! makes (CR 122.2, 509.1g, 603.10a, 608.2h): the tail of a `TriggerPend` row (`gx_state`'s `spill::kept`).
//!
//! Every trigger that holds the object's last-known row carries them, whichever ability reads
//! them: the row is one for all of them, and the first to be written makes it.
//!
//! Cost: one length test a trigger; the rest only when the batch kept some
//! (`act::lki::left::any_kept`).

use gx_state::event::emit::{KeptCells, staged_len};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d08_triggers::Pending;
use gx_view::derive::{Buffer, Source};

use super::TrigError;
use super::group::{MAX_GROUP_WORDS, RUN_WORDS};
use crate::act::lki::{KEPT_TAIL, LeftRows};

/// The objects trigger `p` is about when it holds no event group.
pub(super) fn own(p: &Pending) -> impl Fn(u32) -> bool {
    let own = [p.source, p.subject];
    move |o| own.contains(&o)
}

/// Emits the `TriggerPend` row `ev` of `words`, with what is kept of each object that `holds`
/// says the trigger is about.
#[inline(always)]
pub(super) fn emit_pend<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (ev, words): (Event, &[u16]),
    left: LeftRows<'_>,
    holds: impl Fn(u32) -> bool,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    if left.kept.is_empty() {
        emit::<J, L, G>(g, d, log, &ev, words)?;
        return Ok(());
    }
    // Most triggers are about few objects; only a large event group needs the large buffer.
    if words.len() <= RUN_WORDS {
        const N: usize = RUN_WORDS + KEPT_TAIL;
        return with_tail::<J, L, G, N>(g, d, log, (ev, words), left, &holds);
    }
    const N: usize = MAX_GROUP_WORDS + KEPT_TAIL;
    with_tail::<J, L, G, N>(g, d, log, (ev, words), left, &holds)
}

#[cold]
#[inline(never)]
fn with_tail<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized, const N: usize>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (ev, words): (Event, &[u16]),
    left: LeftRows<'_>,
    holds: &dyn Fn(u32) -> bool,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let len = staged_len(K::TriggerPend, &ev, words, 0).ok_or(TrigError::Full)?;
    let mut w = [0u16; N];
    let dst = w.get_mut(..len).ok_or(TrigError::Full)?;
    dst.copy_from_slice(words.get(..len).ok_or(TrigError::Full)?);
    let mut at = len;
    let mut kept = left.kept;
    while let Some((k, rest)) = KeptCells::take(kept) {
        let entry = kept.get(..kept.len() - rest.len()).unwrap_or(&[]);
        if holds(k.obj) {
            let to = w.get_mut(at..at + entry.len()).ok_or(TrigError::Full)?;
            to.copy_from_slice(entry);
            at += entry.len();
        }
        kept = rest;
    }
    let ev = ev.with_c((at - len) as u32);
    emit::<J, L, G>(g, d, log, &ev, w.get(..at).ok_or(TrigError::Full)?)?;
    Ok(())
}
