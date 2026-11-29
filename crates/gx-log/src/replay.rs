//! `gx-log::replay`: replays.
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//! Replication: [12-state-blob.md](../../../docs/hld/12-state-blob.md) ("a
//! replay is a state blob plus the actions and random results after it").
//!
//! A [`Record`] is the starting store (by value, until `gx-blob` gives it a
//! blob form), the actions after it (an opaque `u32` stream until the intent
//! schema of D22 lands), the random results as a `gx_state::rng::Tape` word
//! stream, and the `Full` journal ([`FullRing`]) of the events those produced.
//! [`replay`] re-applies the logged events to a copy of the start, through
//! `gx-state`'s public zone folds, reads every `Chance` result back from the
//! tape instead of a seed, and refolds the chain hash; [`verify`] checks the
//! hash and the final store against the recording.
//!
//! Replay goes through `gx_state::event::emit` (`NoJournal`), so it folds
//! every kind `emit` folds, `Create` included, with the same tallies, dirty
//! bits and checks as the live game; there is no second set of folds. Random
//! rows (`Chance`, `Shuffle`) take their results from the tape and fold as
//! `Tape` rows whatever source the game used, so a replay needs no seed and
//! never advances the start's generator; [`verify`] therefore compares the
//! final store with the generator state left out (03: a replay carries random
//! results, not seeds). A kind `emit` does not fold stops the replay with
//! [`ReplayError::Unsupported`].

use crate::log::{self, FullRing};
use gx_state::event::{
    EmitDerived, EmitError, EmitStore, Event, EventKind, Purpose, SourceFlag, emit,
};
use gx_state::journal::NoJournal;
use gx_state::rng::{ChanceError, ChanceSource, MAX_SHUFFLE, Recorder, Tape};
use gx_state::zone::{self, MoveError};

/// A store a replay folds into: any `emit` store that copies and compares
/// (one impl per seat-count layout, through `EmitStore`).
pub trait ReplayStore: EmitStore + Copy + PartialEq {
    /// The store header's generator bytes.
    fn generator(&self) -> [u8; 32];
}

impl ReplayStore for gx_state::store::n4::Store {
    fn generator(&self) -> [u8; 32] {
        self.header.rng
    }
}

impl ReplayStore for gx_state::store::n8::Store {
    fn generator(&self) -> [u8; 32] {
        self.header.rng
    }
}

/// A recording: the start, the actions and random results after it, and the
/// `Full` journal of the events they produced (12 "Replication").
pub struct Record<St> {
    /// The starting store.
    pub start: St,
    actions: Vec<u32>,
    tape: Vec<u32>,
    /// The `Full` journal.
    pub log: FullRing,
}

/// Action words a [`Record`] holds: one per `Full` ring row, so the actions of
/// any log the ring replays fit (14 "`Full` journal ring").
pub const ACTION_WORDS: usize = log::RING_ROWS;
/// Random-result words a [`Record`] holds: two per ring row (a `Chance` is
/// three words, a 99-card `Shuffle` 101, and neither is most rows).
pub const TAPE_WORDS: usize = 2 * log::RING_ROWS;

/// A [`Record`] buffer is full: the recording stops with a checked error,
/// never a reallocation (sign-off `log.ring`: 0 allocations per transition).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RecordFull;

impl<St: ReplayStore> Record<St> {
    /// An empty recording from `start`. Its allocations, the ring and the
    /// action and tape buffers, all inside `log.ring`, are made here once.
    pub fn new(start: St) -> Self {
        let (actions, tape) = {
            gx_alloc::alloc_scope!(log.ring);
            (
                Vec::with_capacity(ACTION_WORDS),
                Vec::with_capacity(TAPE_WORDS),
            )
        };
        Self {
            start,
            actions,
            tape,
            log: FullRing::new(),
        }
    }

    /// Appends one action word (opaque until D22's intent schema); a full
    /// action buffer is refused, never grown.
    pub fn push_action(&mut self, a: u32) -> Result<(), RecordFull> {
        if self.actions.len() == self.actions.capacity() {
            return Err(RecordFull);
        }
        self.actions.push(a);
        Ok(())
    }

    fn push_tape(&mut self, words: &[u32]) -> Result<(), ChanceError> {
        if self.tape.capacity() - self.tape.len() < words.len() {
            return Err(ChanceError::TapeFull);
        }
        self.tape.extend_from_slice(words);
        Ok(())
    }

    /// Records a `Chance` result in the tape encoding of `gx_state::rng`.
    pub fn push_chance(
        &mut self,
        purpose: Purpose,
        bound: u32,
        value: u32,
    ) -> Result<(), ChanceError> {
        let mut buf = [0u32; 3];
        let mut r = Recorder::new(&mut buf);
        r.chance(purpose, bound, value)?;
        let words = r.words();
        self.push_tape(words)
    }

    /// Records a `Shuffle` order in the tape encoding of `gx_state::rng`.
    pub fn push_shuffle(&mut self, order: &[u16]) -> Result<(), ChanceError> {
        let mut buf = [0u32; MAX_SHUFFLE + 2];
        let mut r = Recorder::new(&mut buf);
        r.shuffle(order)?;
        let words = r.words();
        self.push_tape(words)
    }

    /// Logs one event in the `Full` journal.
    pub fn record(&mut self, ev: &Event) {
        self.log.append(ev);
    }

    /// The action stream.
    pub fn actions(&self) -> &[u32] {
        &self.actions
    }

    /// The random results, as `Tape` words.
    pub fn tape(&self) -> &[u32] {
        &self.tape
    }
}

impl<St> Drop for Record<St> {
    fn drop(&mut self) {
        gx_alloc::alloc_scope!(log.ring);
        drop(core::mem::take(&mut self.actions));
        drop(core::mem::take(&mut self.tape));
    }
}

/// Why a replay stopped. `index` is the event's position in the log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReplayError {
    /// A kind replay cannot fold yet.
    Unsupported { index: u32, kind: u8 },
    /// A `ZoneMove` whose object no longer resolves, or whose cause byte is unknown.
    BadRow { index: u32 },
    /// A store fold refused the event.
    Move { index: u32, err: MoveError },
    /// The tape could not supply a result.
    Chance { index: u32, err: ChanceError },
    /// The tape's result differs from the logged one.
    ChanceValue { index: u32, logged: u32, tape: u32 },
    /// The log's ring has wrapped over its first rows: replay from game start
    /// needs the export ring, or a state-blob checkpoint and the rows after it
    /// (12; 14 "`Full` journal ring").
    Overwritten { oldest: u64 },
    /// Random results left on the tape after the last event.
    TapeLeft { draws: u32 },
    /// The refolded chain hash differs from the recording's.
    Hash { recorded: u64, replayed: u64 },
    /// The final store differs from the expected one.
    Store,
    /// `emit` refused the row for another reason (a capacity stall, a
    /// divergence, a mark error).
    Emit { index: u32, err: EmitError },
}

/// What a replay produced.
pub struct Replayed<St> {
    /// The store after the last event.
    pub store: St,
    /// The chain hash refolded over the applied rows.
    pub hash: u64,
    /// Events applied.
    pub events: u32,
}

/// Re-applies every logged event of `rec` to a copy of its start through
/// `emit`, with random results from its tape and no seed. Allocates nothing.
pub fn replay<St: ReplayStore>(rec: &Record<St>) -> Result<Replayed<St>, ReplayError> {
    let mut st = rec.start;
    let mut d = <St::Derived as EmitDerived>::ZERO;
    let mut tape = Tape::new(&rec.tape);
    let mut hash = log::SEED;
    let mut index = 0u32;
    let mut order = [0u16; MAX_SHUFFLE];
    if rec.log.oldest() != 0 {
        return Err(ReplayError::Overwritten {
            oldest: rec.log.oldest(),
        });
    }
    for row in rec.log.rows() {
        apply(
            &mut st,
            &mut d,
            &mut tape,
            &mut order,
            index,
            &Event::from_bytes(row),
        )?;
        hash = log::step(hash, row);
        index += 1;
    }
    if !tape.is_done() {
        return Err(ReplayError::TapeLeft {
            draws: tape.draws(),
        });
    }
    Ok(Replayed {
        store: st,
        hash,
        events: index,
    })
}

/// Replays `rec` and checks the refolded hash against its log's and the
/// final store against `expected`, generator state aside (module doc).
pub fn verify<St: ReplayStore>(
    rec: &Record<St>,
    expected: &St,
) -> Result<Replayed<St>, ReplayError> {
    let r = replay(rec)?;
    if r.hash != rec.log.hash() {
        return Err(ReplayError::Hash {
            recorded: rec.log.hash(),
            replayed: r.hash,
        });
    }
    let mut r = r;
    let replayed = *r.store.regions().rng;
    *r.store.regions().rng = expected.generator();
    let same = r.store == *expected;
    *r.store.regions().rng = replayed;
    if !same {
        return Err(ReplayError::Store);
    }
    Ok(r)
}

fn apply<St: ReplayStore>(
    st: &mut St,
    d: &mut St::Derived,
    tape: &mut Tape<'_>,
    order: &mut [u16; MAX_SHUFFLE],
    index: u32,
    row: &Event,
) -> Result<(), ReplayError> {
    let bad = ReplayError::BadRow { index };
    let tape_err = |err| ReplayError::Chance { index, err };
    let mut ev = *row;
    let mut len = 0;
    match ev.event_kind() {
        Some(EventKind::Chance) => {
            let purpose = Purpose::from_u8(ev.cause).ok_or(bad)?;
            let got = tape.chance(purpose, ev.a).map_err(tape_err)?;
            if got != ev.b {
                return Err(ReplayError::ChanceValue {
                    index,
                    logged: ev.b,
                    tape: got,
                });
            }
            ev = ev.with_flags(SourceFlag::Tape as u8);
        }
        Some(EventKind::Shuffle) => {
            let r = st.regions();
            let lib = zone::library(ev.seat() as usize);
            let h = zone::header_of(r.index, lib).filter(|_| (ev.seat() as usize) < r.n);
            len = h.map(|h| r.zones[h].len as usize).ok_or(bad)?;
            if len > MAX_SHUFFLE {
                return Err(bad);
            }
            tape.shuffle(&mut order[..len]).map_err(tape_err)?;
            ev = ev.with_flags(SourceFlag::Tape as u8).with_c(0);
        }
        _ => {}
    }
    emit::<NoJournal, (), St>(st, d, &mut (), &ev, &order[..len]).map_err(|err| match err {
        EmitError::Move(err) => ReplayError::Move { index, err },
        EmitError::Undefined(_) | EmitError::Unsupported(_) => ReplayError::Unsupported {
            index,
            kind: row.kind,
        },
        EmitError::Stale(_) | EmitError::BadOperand(_) => bad,
        err => ReplayError::Emit { index, err },
    })?;
    Ok(())
}
