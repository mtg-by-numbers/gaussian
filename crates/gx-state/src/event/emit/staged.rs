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
use super::triggers::{
    LKI_WORDS as TRIG_LKI_WORDS, RECORD_WORDS as TRIG_RECORD_WORDS, delayed_add, group_lki_cause,
    pend, pending_lki, source_lki_cause,
};
use super::{K, Regions};
use crate::event::{Event, SourceFlag};
#[cfg(doc)]
use crate::journal::FullLog;
use crate::journal::StagedLog;
use crate::rng::{ChanceSource, MAX_SHUFFLE, Rng, Xoshiro256};
use crate::zone;

/// u16 words a staged payload carries a departed object's facts word in
/// (D-ARCH1): the low word first.
const FACTS_WORDS: usize = crate::facts::WORDS;

/// [`FACTS_WORDS`] when the payload's bit is set, else 0.
const fn facts_words(bit: bool) -> usize {
    if bit { FACTS_WORDS } else { 0 }
}

/// Writes the list of staged kinds once, for the mask `emit` tests and the
/// array the const check below reads.
macro_rules! staged_kinds {
    ($($k:ident),+ $(,)?) => {
        /// The kinds whose row hands the log a staged payload ([`stage`]'s
        /// arms; #476 item 1): `emit` tests this constant before the
        /// out-of-line [`stage`] call, so a row of any other kind (most rows)
        /// never makes it.
        pub const STAGED_KINDS: u128 = $(K::$k.mask())|+;
        const STAGED: &[K] = &[$(K::$k),+];
    };
}
staged_kinds!(
    Shuffle,
    LibraryOrder,
    LibraryRandomBottom,
    FramePush,
    CeAdd,
    TriggerPend,
    PendingLki,
    TargetLki,
    GroupLki,
    SourceLki,
    DelayedAdd,
    ShieldAdd,
);
// One bit per listed kind: no kind is listed twice.
const _: () = assert!(STAGED_KINDS.count_ones() as usize == STAGED.len());

/// Staged lookup table indexed by ordinal (avoids a 128-bit shift per `emit`).
const STAGED_TABLE: [bool; 256] = {
    let mut t = [false; 256];
    let mut out: &mut [bool] = &mut t;
    let mut i = 0u32;
    while let [o, tail @ ..] = out {
        *o = (i < 128 && STAGED_KINDS & (1u128 << i) != 0)
            || i == K::PatchAdd as u32
            || i == K::SetLki as u32;
        i += 1;
        out = tail;
    }
    t
};

/// Whether row `ev` of kind `kind` hands the log a staged payload: a kind in
/// [`STAGED_KINDS`] (or internal `PatchAdd`), and a `FramePush` only with a
/// body. A constant test `emit` and `emit_control` make before calling [`stage`].
#[inline]
pub(super) fn stages(kind: K, ev: &Event) -> bool {
    STAGED_TABLE.get(kind as usize).copied().unwrap_or(false)
        && !(kind == K::FramePush && ev.a == NO_BODY)
        && !(matches!(kind, K::CeAdd | K::PatchAdd) && ev.flags() & super::ce::ADD_MADE != 0)
}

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
    // `LibraryOrder` and `LibraryRandomBottom` read their words at `c`, every other row at `a`.
    let at = if matches!(kind, K::LibraryOrder | K::LibraryRandomBottom) {
        ev.c()
    } else {
        ev.a
    } as usize;
    let words = payload.get(at..).unwrap_or(&[]);
    let set_words = r.locked.len() / super::ce::scope::SETS as usize;
    let Some(n) = staged_len(kind, ev, words, set_words) else {
        debug_assert!(!stages(kind, ev), "a staged kind with no length");
        return;
    };
    // The fold read these words, so they are present; a short payload hands
    // what there is and the replay reports the gap.
    log.stage(ev, words.get(..n).unwrap_or(words));
}

/// The staged words row `ev` (of kind `kind`) reads at its offset, the one
/// rule the writer ([`stage`]) and the replay (`gx_log::replay`) both use
/// (#439): `staged` is the payload from that offset (`c` for `LibraryOrder`
/// and `LibraryRandomBottom`, `a` for the others) and `set_words` the u32 words of one
/// locked set. A `FramePush` body; a `CeAdd` record, and its locked set when
/// its scope names one; a `TriggerPend` record, its LKI images and its event
/// group; a `PendingLki` image; a `DelayedAdd` or `ShieldAdd` record; a
/// `LibraryOrder`'s header word or `LibraryRandomBottom`'s count word and the ids it counts. `None` for a row with
/// no staged entry (a `Shuffle`'s order goes to the tape), or whose words
/// are too short to say.
pub fn staged_len(kind: K, ev: &Event, staged: &[u16], set_words: usize) -> Option<usize> {
    match kind {
        K::FramePush if ev.a != NO_BODY => {
            Some((((ev.c() >> 8) & 0xfff) as usize * 8).saturating_sub(frame::HEADER) / 2)
        }
        K::CeAdd if ev.flags() & super::ce::ADD_MADE != 0 => None,
        K::CeAdd => {
            let locked = super::ce::record_from_words(staged)
                .and_then(|rec| super::ce::scope::set(rec.scope))
                .is_some();
            Some(super::ce::RECORD_WORDS + if locked { 2 * set_words } else { 0 })
        }
        K::TriggerPend => {
            let lkis = usize::from(ev.cause & pend::SUBJECT_LKI != 0)
                + usize::from(ev.cause & pend::SOURCE_LKI != 0);
            let facts = usize::from(ev.cause & pend::SUBJECT_FACTS != 0)
                + usize::from(ev.cause & pend::SOURCE_FACTS != 0);
            let mut n = TRIG_RECORD_WORDS + lkis * TRIG_LKI_WORDS + facts * FACTS_WORDS;
            if ev.cause & pend::GROUP != 0 {
                // The group count follows the images and their facts words.
                let count = usize::from(*staged.get(n)?);
                let per = 2
                    + usize::from(ev.cause & pend::GROUP_LKI != 0) * (TRIG_LKI_WORDS)
                    + usize::from(
                        ev.cause & pend::GROUP_LKI != 0 && ev.cause & pend::GROUP_FACTS != 0,
                    ) * FACTS_WORDS;
                n += 1 + count * per;
            }
            // The counters of the objects that left (`triggers::spill`'s `kept`).
            Some(n + ev.c() as usize)
        }
        K::PendingLki => Some(TRIG_LKI_WORDS + facts_words(ev.cause & pending_lki::FACTS != 0)),
        K::GroupLki => Some(TRIG_LKI_WORDS + facts_words(ev.cause & group_lki_cause::FACTS != 0)),
        K::SourceLki => Some(TRIG_LKI_WORDS + facts_words(ev.cause & source_lki_cause::FACTS != 0)),
        K::TargetLki => Some(TRIG_LKI_WORDS),
        K::SetLki => Some(if ev.cause == 1 { 0 } else { TRIG_LKI_WORDS }),
        K::DelayedAdd if ev.cause & delayed_add::SOURCE != 0 => {
            Some(TRIG_LKI_WORDS + facts_words(ev.cause & delayed_add::FACTS != 0))
        }
        K::DelayedAdd => Some(TRIG_RECORD_WORDS),
        K::ShieldAdd if ev.cause & super::shields::shield_add::SOURCE != 0 => {
            Some(TRIG_LKI_WORDS + facts_words(ev.cause & super::shields::shield_add::FACTS != 0))
        }
        K::ShieldAdd => Some(super::shields::SHIELD_WORDS),
        K::PatchAdd => Some(super::patch::PATCH_WORDS),
        K::LibraryOrder => staged.first().map(|h| 1 + usize::from(h & 0xff)),
        K::LibraryRandomBottom => staged.first().map(|&c| 1 + usize::from(c)),
        _ => None,
    }
}

/// A `Shuffle`'s order: the staged one at `c` when the row has one (a
/// `Tape` or `Search` row, or an `Rng` row whose staged order the fold
/// compared with its own draw, `EmitError::Divergence` otherwise), else, for
/// a bare `Rng` row, the one the fold drew, redrawn from `rng`. Only that
/// redraw zeroes and fills a buffer (#476 item 3a).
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
    let at = ev.c() as usize;
    if let Some(order) = payload.get(at..at + len) {
        log.stage(ev, order);
        return;
    }
    let Some(g) = rng else {
        debug_assert!(false, "shuffle_order: short payload");
        return;
    };
    let mut buf = [0u16; MAX_SHUFFLE];
    let Some(order) = buf.get_mut(..len) else {
        return;
    };
    if Rng::new(g).shuffle(order).is_err() {
        debug_assert!(false, "shuffle_order: Rng::shuffle failed");
        return;
    }
    log.stage(ev, order);
}
