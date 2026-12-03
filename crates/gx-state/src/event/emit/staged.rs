//! The staged-payload seam of the `Full` log (03 "Invariants and verify";
//! #371): the words each row's fold read, handed to a log that is a
//! [`StagedLog`] ([`FullLog::staged`] is `Some`), so a record fed by the
//! game alone replays.
//!
//! Every call here sits behind `J::RECORDS_EVENTS` and `FullLog::staged`,
//! a constant and a default that inlines to `None`, so under `NoJournal`,
//! `Undo`, or a `Full` log that only hashes rows, the seam compiles to
//! nothing. Nothing here allocates: a
//! staged word slice is the caller's payload or, for an `Rng` shuffle, an
//! order redrawn on the stack from the generator the fold started from.

use super::control::{NO_BODY, frame};
use super::triggers::{LKI_WORDS as TRIG_LKI_WORDS, RECORD_WORDS as TRIG_RECORD_WORDS, pend};
use super::{K, Regions};
use crate::event::{Event, SourceFlag};
#[cfg(doc)]
use crate::journal::FullLog;
use crate::journal::StagedLog;
use crate::rng::{ChanceSource, MAX_SHUFFLE, Rng, Xoshiro256};
use crate::zone;

/// The generator an `Rng` `Shuffle` folds from, taken before its fold
/// advances it: [`stage`] redraws the same order from it. `None` for any
/// other row.
#[inline]
pub(super) fn rng_before<B: ?Sized>(r: &Regions<'_, B>, kind: K, ev: &Event) -> Option<Xoshiro256> {
    (kind == K::Shuffle && ev.flags() == SourceFlag::Rng as u8)
        .then(|| Xoshiro256::from_bytes(&r.header.rng))
        .flatten()
}

/// Hands `log` the staged payload of `ev`, a row its fold just accepted, when
/// it has one ([`StagedLog::stage`]). `rng` is [`rng_before`]'s generator.
#[inline(never)]
pub(super) fn stage<L: StagedLog + ?Sized, B: ?Sized>(
    log: &mut L,
    r: &Regions<'_, B>,
    kind: K,
    ev: &Event,
    payload: &[u16],
    rng: Option<Xoshiro256>,
) {
    if kind == K::Shuffle {
        shuffle_order(log, r, ev, payload, rng);
        return;
    }
    if kind == K::LibraryOrder {
        // The header word and the slot ids it counts, at `c`.
        let at = ev.c() as usize;
        let n = payload.get(at).map_or(0, |h| 1 + usize::from(h & 0xff));
        if let Some(words) = payload.get(at..at + n) {
            log.stage(ev, words);
        }
        return;
    }
    let at = ev.a as usize;
    let n = match kind {
        K::FramePush if ev.a != NO_BODY => {
            (((ev.c() >> 8) & 0xfff) as usize * 8).saturating_sub(frame::HEADER) / 2
        }
        K::CeAdd => {
            let set_words = r.locked.len() / super::ce::scope::SETS as usize;
            let locked = payload
                .get(at..)
                .and_then(super::ce::record_from_words)
                .and_then(|rec| super::ce::scope::set(rec.scope))
                .is_some();
            super::ce::RECORD_WORDS + if locked { 2 * set_words } else { 0 }
        }
        K::TriggerPend => {
            let lkis = usize::from(ev.cause & pend::SUBJECT_LKI != 0)
                + usize::from(ev.cause & pend::SOURCE_LKI != 0);
            let mut n = TRIG_RECORD_WORDS + lkis * TRIG_LKI_WORDS;
            if ev.cause & pend::GROUP != 0
                && let Some(&count) = payload.get(at + n)
            {
                let per = 2 + usize::from(ev.cause & pend::GROUP_LKI != 0) * TRIG_LKI_WORDS;
                n += 1 + usize::from(count) * per;
            }
            n
        }
        K::PendingLki => TRIG_LKI_WORDS,
        K::TargetLki => TRIG_LKI_WORDS,
        K::DelayedAdd => TRIG_RECORD_WORDS,
        K::ShieldAdd => super::shields::SHIELD_WORDS,
        _ => return,
    };
    // The fold read these words, so they are present; a short payload hands
    // what there is and the replay reports the gap.
    let words = payload.get(at..).unwrap_or(&[]);
    log.stage(ev, words.get(..n).unwrap_or(words));
}

/// A `Shuffle`'s order: the staged one at `c` for a `Tape` row (a kept
/// shuffle re-emitted at rollback, or a recorded game), else the one the fold
/// drew from `rng`.
fn shuffle_order<L: StagedLog + ?Sized, B: ?Sized>(
    log: &mut L,
    r: &Regions<'_, B>,
    ev: &Event,
    payload: &[u16],
    rng: Option<Xoshiro256>,
) {
    let seat = ev.seat() as usize;
    let Some(len) = zone::header_of(r.index, zone::library(seat))
        .filter(|_| seat < r.n)
        .and_then(|h| r.zones.get(h))
        .map(|h| h.len as usize)
        .filter(|&n| n <= MAX_SHUFFLE)
    else {
        debug_assert!(
            false,
            "shuffle_order: missing library header, seat out of range, or length exceeds MAX_SHUFFLE"
        );
        return;
    };
    let mut buf = [0u16; MAX_SHUFFLE];
    let order = match (rng, buf.get_mut(..len)) {
        (Some(g), Some(order)) => {
            if Rng::new(g).shuffle(order).is_err() {
                debug_assert!(false, "shuffle_order: Rng::shuffle failed");
                return;
            }
            &*order
        }
        _ => {
            let at = ev.c() as usize;
            match payload.get(at..at + len) {
                Some(o) => o,
                None => {
                    debug_assert!(false, "shuffle_order: short payload");
                    return;
                }
            }
        }
    };
    log.stage(ev, order);
}
