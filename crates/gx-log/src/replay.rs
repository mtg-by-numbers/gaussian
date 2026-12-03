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
//! Replay goes through `gx_state::event::emit` (`Full`, capturing the chain hash), so it folds
//! every kind `emit` folds, `Create` included, with the same tallies, dirty
//! bits and checks as the live game; there is no second set of folds. Random
//! rows (`Chance`, `Shuffle`) take their results from the tape and fold as
//! `Tape` rows whatever source the game used, so a replay needs no seed and
//! never advances the start's generator; [`verify`] therefore compares the
//! final store with the generator state left out (03: a replay carries random
//! results, not seeds). A kind `emit` does not fold stops the replay with
//! [`ReplayError::Unsupported`].
//!
//! Out-of-band payloads travel beside the ring: the staged payload of a
//! `FramePush` with a body, a `CeAdd`, a `TriggerPend` and a `DelayedAdd`
//! ([`Record::push_body`], [`payload_words`]; a `LibraryOrder`'s header and ids) and a `Shuffle` order (the
//! tape). Batch ids follow 03 "Event batches", and replay never guesses
//! them (#486): every row that opens a batch carries the id `next_batch`
//! handed out for it (a single event is a batch of one; a kept row
//! re-emitted after a rollback takes a fresh one), so a row whose id is the
//! header's `batch_next` opens a batch and replay takes that id through
//! `next_batch` as the live game did. Any other id belongs to a batch
//! already open and takes nothing. An id live play takes must be named by a
//! row, or replay ends behind it and `verify` refuses the store. Frame rows
//! (`FramePush`, `FramePop`, `FrameSet`, `SetDecision`, `ChoiceMade`) are the
//! control stack's bookkeeping, which `gx-core` emits at batch 0 without
//! `next_batch`: they open no batch whatever `batch_next` is. Mark rows
//! (`MarkOpen`, `MarkClose`, `SaveLine`; also batch 0) are the undo mark's
//! own state and `emit` refuses them under every journal: [`marks`] applies
//! them to the replay store instead, so a record whose rows sit under an open
//! mark replays to a store holding the same mark and savepoint line (#437).
//! The chain hash is refolded over the rows `emit` accepted and logged under
//! `Full`, with the fields replay rewrites (a random row's source, a shuffle's
//! and a body's payload offset) put back to their recorded values.

mod checkpoint;
mod marks;
mod stamps;
mod words;

use marks::{is_mark_row, mark_row};
use stamps::{BODY_ENTRIES, EntryStamp, TAPE_ENTRIES};

pub use words::payload_words;
use words::{Cursor, frame_row};

use crate::log::{self, FullRing};
use gx_state::event::emit::NO_BODY;
use gx_state::event::{
    EmitDerived, EmitError, EmitStore, Event, EventKind, Purpose, SourceFlag, emit, next_batch,
};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, StagedLog};
use gx_state::rng::{ChanceError, ChanceSource, MAX_SHUFFLE, Recorder, Tape};
use gx_state::zone::{self, MoveError};

/// A store a replay folds into: any `emit` store that copies and compares
/// (one impl per seat-count layout, through `EmitStore`).
pub trait ReplayStore: EmitStore + Copy + PartialEq {
    /// u32 words of one locked set (S/32): a `CeAdd` with a locked scope
    /// stages them after its record.
    const SET_WORDS: usize;
    /// The store header's generator bytes.
    fn generator(&self) -> [u8; 32];
}

impl ReplayStore for gx_state::store::n4::Store {
    const SET_WORDS: usize = gx_state::store::n4::SET_WORDS;
    fn generator(&self) -> [u8; 32] {
        self.header.rng
    }
}

impl ReplayStore for gx_state::store::n8::Store {
    const SET_WORDS: usize = gx_state::store::n8::SET_WORDS;
    fn generator(&self) -> [u8; 32] {
        self.header.rng
    }
}

/// A recording: the start, the actions and random results after it, and the
/// `Full` journal of the events they produced (12 "Replication").
///
/// It rolls back with its log (F32): every action, tape entry and staged
/// entry is stamped with the log's tail when it was pushed (one stamp per
/// entry, not per word: #476 item 2). Tape and staged entries are pushed
/// before the row they feed, so a restore to a mark at tail `t` drops every
/// entry stamped `t` or later together with the rows. An action is
/// pushed at its commit, after `apply` returned `Ok` (#487): its stamp is
/// the tail after its rows (an answer always logs its `ChoiceMade`, so the
/// stamp is past every mark taken before it), and a restore to `t` drops
/// the actions stamped after `t`. A mark the answer opened and undid inside
/// `apply` (a batch guard, the inner-mark retry of a cast) never sees the
/// action. Used as the `Full` journal itself ([`FullLog`] for `Record`), a
/// rollback of the game rolls the recording back in the same call.
///
/// One path records a row (#488): [`Record::record`] and
/// [`FullLog::append`] are the same call (a `Chance` row's result goes to the
/// tape from the row), and [`Record::record_with`] and [`StagedLog::stage`]
/// stage the same words (a shuffle order to the tape, any other payload to
/// the body words), so no row is recorded twice or missed.
pub struct Record<St> {
    /// The starting store.
    pub start: St,
    actions: Vec<u32>,
    tape: Vec<u32>,
    /// The staged stream: [`STAGED_VERSION`], then one entry per staged row,
    /// each a header (two words: the row's kind in bits 0 to 7, the word
    /// count in bits 8 to 31) and its words (#439).
    bodies: Vec<u16>,
    /// Log tail at each action push.
    action_tails: Vec<u64>,
    /// One stamp per tape push (a `Chance` or a `Shuffle` order).
    tape_entries: Vec<EntryStamp>,
    /// One stamp per staged entry.
    body_entries: Vec<EntryStamp>,
    /// The `Full` journal.
    pub log: FullRing,
    /// Log tail of the first push the record's buffers refused
    /// ([`StagedLog::stage`], a `Chance` row): while `Some`, the record no
    /// longer replays ([`ReplayError::RecordFull`]). Rolling back to a mark
    /// at or before that tail drops the lost row and clears it (CR 733.1,
    /// 734.1). Read it with [`Record::is_lost`].
    lost_at: Option<u64>,
    /// The chain hash at the record's start: `SEED`, or the hash at its last
    /// [`Record::checkpoint`].
    base_hash: u64,
    /// The log tail at the record's start: 0, or the tail at its last
    /// checkpoint. The ring holds every row from it while it has not
    /// wrapped.
    base_tail: u64,
}

/// Action words a [`Record`] holds: one per `Full` ring row, so the actions of
/// any log the ring replays fit (14 "`Full` journal ring").
pub const ACTION_WORDS: usize = log::RING_ROWS;
/// Random-result words a [`Record`] holds: two per ring row (a `Chance` is
/// three words, a 99-card `Shuffle` 101, and neither is most rows).
pub const TAPE_WORDS: usize = 2 * log::RING_ROWS;
/// Staged payload words a [`Record`] holds (frame bodies, effect, trigger
/// and delayed records, LKI images): one per ring row, 64 KiB.
///
/// Not sized for the worst case (#488): a `FramePush` body is up to the
/// size field's 4,095 eight-byte units, 16,380 words less its header, so
/// the worst staged payload over [`log::RING_ROWS`] rows is about 1 GiB,
/// far over the 1 MiB a record may hold. The record refuses instead, early
/// and explicitly: the push that does not fit marks it lost
/// ([`Record::is_lost`], visible after the transition that overflowed),
/// [`Record::record_with`] returns [`RecordFull`], and replay and verify
/// refuse it ([`ReplayError::RecordFull`]) before folding a row.
pub const BODY_WORDS: usize = log::RING_ROWS;

/// The version of the staged stream's framing: the first word of
/// [`Record::bodies`] (12 "Invariants and verify"). A replay of another
/// version is [`ReplayError::StagedVersion`].
pub const STAGED_VERSION: u16 = 1;

/// Words of a staged entry's header: a u32, low word first.
const HEADER_WORDS: usize = 2;

/// A [`Record`] buffer is full: the recording stops with a checked error,
/// never a reallocation (sign-off `log.ring`: 0 allocations per transition).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RecordFull;

impl<St: ReplayStore> Record<St> {
    /// An empty recording from `start`. Its allocations, the ring and the
    /// action and tape buffers, all inside `log.ring`, are made here once.
    pub fn new(start: St) -> Self {
        let (actions, tape, mut bodies, action_tails, tape_entries, body_entries) = {
            gx_alloc::alloc_scope!(log.ring);
            (
                Vec::with_capacity(ACTION_WORDS),
                Vec::with_capacity(TAPE_WORDS),
                Vec::with_capacity(BODY_WORDS),
                Vec::with_capacity(ACTION_WORDS),
                Vec::with_capacity(TAPE_ENTRIES),
                Vec::with_capacity(BODY_ENTRIES),
            )
        };
        bodies.push(STAGED_VERSION);
        Self {
            start,
            actions,
            tape,
            bodies,
            action_tails,
            tape_entries,
            body_entries,
            log: FullRing::new(),
            lost_at: None,
            base_hash: log::SEED,
            base_tail: 0,
        }
    }

    /// Restores the log to `mark` and drops every tape and staged entry
    /// pushed at or after its tail, and every action committed after it
    /// (F32, #487): one binary search over the entries of each buffer
    /// (#476 item 2). Clears a loss recorded at or after `mark.ring_tail`
    /// (CR 733.1, 734.1). Refused, changing nothing, when the log refuses
    /// the mark.
    pub fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.log.restore(mark)?;
        let t = mark.ring_tail;
        let a = self.action_tails.partition_point(|&s| s <= t);
        self.actions.truncate(a);
        self.action_tails.truncate(a);
        stamps::cut(&mut self.tape, &mut self.tape_entries, t);
        stamps::cut(&mut self.bodies, &mut self.body_entries, t);
        if self.lost_at.is_some_and(|at| t <= at) {
            self.lost_at = None;
        }
        Ok(())
    }

    /// Appends one action word (opaque until D22's intent schema) at its
    /// commit: called after the action's `apply` returned `Ok`, so it is
    /// stamped with the tail after its rows and no mark opened and undone
    /// inside `apply` drops it (#487). A full action buffer is refused,
    /// never grown.
    pub fn push_action(&mut self, a: u32) -> Result<(), RecordFull> {
        if self.actions.len() == self.actions.capacity() {
            return Err(RecordFull);
        }
        self.action_tails.push(self.log.len());
        self.actions.push(a);
        Ok(())
    }

    fn push_tape(&mut self, words: &[u32]) -> Result<(), ChanceError> {
        let full = self.tape.capacity() - self.tape.len() < words.len()
            || self.tape_entries.len() == self.tape_entries.capacity();
        if full {
            return Err(ChanceError::TapeFull);
        }
        let stamp = EntryStamp::at(self.log.len(), self.tape.len());
        self.tape_entries.push(stamp);
        self.tape.extend_from_slice(words);
        Ok(())
    }

    /// Records a `Chance` result in the tape encoding of `gx_state::rng`.
    fn push_chance(&mut self, purpose: Purpose, bound: u32, value: u32) -> Result<(), ChanceError> {
        let mut buf = [0u32; 3];
        let mut r = Recorder::new(&mut buf);
        r.chance(purpose, bound, value)?;
        let words = r.words();
        self.push_tape(words)
    }

    /// Records a `Shuffle` order in the tape encoding of `gx_state::rng`.
    fn push_shuffle(&mut self, order: &[u16]) -> Result<(), ChanceError> {
        let mut buf = [0u32; MAX_SHUFFLE + 2];
        let mut r = Recorder::new(&mut buf);
        r.shuffle(order)?;
        let words = r.words();
        self.push_tape(words)
    }

    /// Records one staged entry of row `ev`, in log order: its header
    /// ([`stamps::header`]) and `words`. A full body buffer, counting the
    /// header, is refused and nothing is written, never grown.
    fn push_body(&mut self, ev: &Event, words: &[u16]) -> Result<(), RecordFull> {
        let full = self.bodies.capacity() - self.bodies.len() < HEADER_WORDS + words.len()
            || self.body_entries.len() == self.body_entries.capacity();
        if full {
            return Err(RecordFull);
        }
        let stamp = EntryStamp::at(self.log.len(), self.bodies.len());
        self.body_entries.push(stamp);
        self.bodies
            .extend_from_slice(&stamps::header(ev.kind, words.len()));
        self.bodies.extend_from_slice(words);
        Ok(())
    }

    /// Whether a full buffer refused words the game handed this record
    /// (#488): it no longer replays ([`ReplayError::RecordFull`]).
    pub fn is_lost(&self) -> bool {
        self.lost_at.is_some()
    }

    /// Records the first log tail at which a buffer push was refused, keeping
    /// any earlier loss position intact.
    fn mark_lost(&mut self) {
        self.lost_at.get_or_insert(self.log.len());
    }

    /// Stages the out-of-band words of the row the next [`Record::record`]
    /// logs: a `Shuffle`'s order onto the tape, any other payload into the
    /// body words. A full buffer marks the record lost.
    fn stage_words(&mut self, ev: &Event, words: &[u16]) {
        let ok = if ev.event_kind() == Some(EventKind::Shuffle) {
            self.push_shuffle(words).is_ok()
        } else {
            self.push_body(ev, words).is_ok()
        };
        if !ok {
            self.mark_lost();
        }
    }

    /// Logs one event in the `Full` journal; a `Chance` row's result goes to
    /// the tape from the row itself (an unknown purpose, or a full tape,
    /// marks the record lost). The one path every row takes, the game's
    /// [`FullLog::append`] included.
    pub fn record(&mut self, ev: &Event) {
        if ev.event_kind() == Some(EventKind::Chance) {
            let ok =
                Purpose::from_u8(ev.cause).is_some_and(|p| self.push_chance(p, ev.a, ev.b).is_ok());
            if !ok {
                self.mark_lost();
            }
        }
        self.log.append(ev);
    }

    /// Logs one event with the staged words it read from `payload`, as the
    /// game's [`StagedLog::stage`] and [`FullLog::append`] do: a row with a
    /// staged payload ([`payload_words`]) takes its words at `a`; a
    /// `Shuffle` takes its order, the payload from `c` to its end. A payload
    /// too short for the row is refused with nothing recorded; a full
    /// buffer records the row and returns [`RecordFull`] (the record is
    /// lost).
    pub fn record_with(&mut self, ev: &Event, payload: &[u16]) -> Result<(), RecordFull> {
        if ev.event_kind() == Some(EventKind::Shuffle) {
            let order = payload.get(ev.c() as usize..).ok_or(RecordFull)?;
            self.stage_words(ev, order);
        } else {
            // `LibraryOrder` and `LibraryRandomBottom` read their payload at `c`.
            let at = if words::payload_at_c(ev) {
                ev.c() as usize
            } else {
                ev.a as usize
            };
            let tail = payload.get(at..).unwrap_or(&[]);
            if let Some(n) = payload_words::<St>(ev, tail) {
                let words = tail.get(..n).ok_or(RecordFull)?;
                self.stage_words(ev, words);
            }
        }
        self.record(ev);
        if self.is_lost() {
            return Err(RecordFull);
        }
        Ok(())
    }

    /// The staged stream: [`STAGED_VERSION`], then each staged entry's
    /// header and words (#439).
    pub fn bodies(&self) -> &[u16] {
        &self.bodies
    }

    /// The staged stream to corrupt in a test of replay's checks (#439).
    #[doc(hidden)]
    pub fn bodies_mut(&mut self) -> &mut [u16] {
        &mut self.bodies
    }

    /// Stamps held: `[actions, tape entries, staged entries]` (#476 item 2).
    pub fn stamp_counts(&self) -> [usize; 3] {
        [
            self.action_tails.len(),
            self.tape_entries.len(),
            self.body_entries.len(),
        ]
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

/// The game's own `Full` log (#371): it takes every row's staged payload
/// from `emit` ([`StagedLog::stage`]: a frame body, a `CeAdd` record and its
/// locked set, a trigger or delayed record and its LKI images into the body
/// words; a shuffle order onto the tape) and every `Chance` result from its
/// row, so a record fed by the game alone replays. Each is stamped with the
/// tail before its row, so a rollback drops it with the row (F32). A full
/// buffer is never grown: the record is marked lost and its replay refused.
impl<St: ReplayStore> FullLog for Record<St> {
    fn staged(&mut self) -> Option<&mut dyn StagedLog> {
        Some(self)
    }
    fn append(&mut self, ev: &Event) {
        self.record(ev);
    }
    fn mark(&self) -> FullMark {
        self.log.mark()
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        self.log.check(mark)
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        Record::restore(self, mark)
    }
}

/// The staging side of the game's own log ([`FullLog::staged`] is `Some`).
impl<St: ReplayStore> StagedLog for Record<St> {
    fn stage(&mut self, ev: &Event, words: &[u16]) {
        self.stage_words(ev, words);
    }
}

impl<St> Drop for Record<St> {
    fn drop(&mut self) {
        gx_alloc::alloc_scope!(log.ring);
        drop(core::mem::take(&mut self.actions));
        drop(core::mem::take(&mut self.tape));
        drop(core::mem::take(&mut self.bodies));
        drop(core::mem::take(&mut self.action_tails));
        drop(core::mem::take(&mut self.tape_entries));
        drop(core::mem::take(&mut self.body_entries));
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
    /// Staged words left over after the last event, or an entry cut short.
    BodiesLeft { words: u32 },
    /// The staged stream's version word is not [`STAGED_VERSION`] (#439).
    StagedVersion { found: u16 },
    /// A staged entry's header names another kind than its row's (#439).
    StagedKind { index: u32 },
    /// A staged entry's recorded word count differs from the count the
    /// staging rule gives its row (`gx_state::event::emit::staged_len`).
    StagedLength {
        index: u32,
        recorded: u32,
        rule: u32,
    },
    /// The refolded chain hash differs from the recording's.
    Hash { recorded: u64, replayed: u64 },
    /// The final store differs from the expected one.
    Store,
    /// The game handed the record, as its `Full` log, more payload or tape
    /// words than its buffers hold: the words it refused are missing.
    RecordFull,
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
    replay_with(rec, |_| {})
}

/// [`replay`], handing `row` each row `emit` logs in the replay (with
/// replay's rewrites put back), in order: a caller compares them with the
/// live log's rows. Allocates nothing. A thin wrapper of [`replay_into`]
/// over buffers on the stack, returning the store by value.
pub fn replay_with<St: ReplayStore>(
    rec: &Record<St>,
    row: impl FnMut(&Event),
) -> Result<Replayed<St>, ReplayError> {
    let mut st = rec.start;
    let mut d = <St::Derived as EmitDerived>::ZERO;
    let f = replay_into(rec, &mut st, &mut d, row)?;
    Ok(Replayed {
        store: st,
        hash: f.hash,
        events: f.events,
    })
}

/// What a replay into caller-owned buffers produced; the store is the
/// caller's ([`replay_into`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Folded {
    /// The chain hash refolded over the applied rows.
    pub hash: u64,
    /// Events applied.
    pub events: u32,
}

/// [`replay_with`] into caller-owned buffers (#488): `st` is overwritten
/// with the start and `d` with a zero `derived`, and the log folds into
/// them in place, so no store or `derived` is copied on the stack and none
/// is returned by value (an eight-seat store and its `derived` are about
/// 440 KB). Allocates nothing.
pub fn replay_into<St: ReplayStore>(
    rec: &Record<St>,
    st: &mut St,
    d: &mut St::Derived,
    mut row: impl FnMut(&Event),
) -> Result<Folded, ReplayError> {
    if rec.is_lost() {
        return Err(ReplayError::RecordFull);
    }
    if rec.log.oldest() != rec.base_tail {
        return Err(ReplayError::Overwritten {
            oldest: rec.log.oldest(),
        });
    }
    let bodies = match rec.bodies.split_first() {
        Some((&STAGED_VERSION, rest)) => rest,
        other => {
            let found = other.map_or(0, |(&v, _)| v);
            return Err(ReplayError::StagedVersion { found });
        }
    };
    *st = rec.start;
    *d = <St::Derived as EmitDerived>::ZERO;
    let mut cx = Cursor {
        tape: Tape::new(&rec.tape),
        bodies,
        order: [0u16; MAX_SHUFFLE],
    };
    let mut hash = rec.base_hash;
    let mut index = 0u32;
    for r in rec.log.rows() {
        let ev = Event::from_bytes(r);
        let logged = if is_mark_row(&ev) {
            mark_row(st, index, u64::from(index), hash, &ev)?
        } else {
            apply(st, d, &mut cx, index, &ev)?
        };
        row(&logged);
        hash = log::step(hash, &logged.to_bytes());
        index += 1;
    }
    if !cx.tape.is_done() {
        return Err(ReplayError::TapeLeft {
            draws: cx.tape.draws(),
        });
    }
    if !cx.bodies.is_empty() {
        return Err(ReplayError::BodiesLeft {
            words: cx.bodies.len() as u32,
        });
    }
    Ok(Folded {
        hash,
        events: index,
    })
}

/// Replays `rec` and checks the refolded hash against its log's and the
/// final store against `expected`, generator state aside (module doc). A
/// thin wrapper of [`verify_into`] over buffers on the stack.
pub fn verify<St: ReplayStore>(
    rec: &Record<St>,
    expected: &St,
) -> Result<Replayed<St>, ReplayError> {
    let mut st = rec.start;
    let mut d = <St::Derived as EmitDerived>::ZERO;
    let f = verify_into(rec, expected, &mut st, &mut d)?;
    Ok(Replayed {
        store: st,
        hash: f.hash,
        events: f.events,
    })
}

/// [`verify`] into caller-owned buffers ([`replay_into`]; #488): `st`
/// holds the replayed store afterwards, its generator as replay left it.
pub fn verify_into<St: ReplayStore>(
    rec: &Record<St>,
    expected: &St,
    st: &mut St,
    d: &mut St::Derived,
) -> Result<Folded, ReplayError> {
    let f = replay_into(rec, st, d, |_| {})?;
    if f.hash != rec.log.hash() {
        return Err(ReplayError::Hash {
            recorded: rec.log.hash(),
            replayed: f.hash,
        });
    }
    let replayed = st.regions().header.rng;
    st.regions().header.rng = expected.generator();
    let same = *st == *expected;
    st.regions().header.rng = replayed;
    if !same {
        return Err(ReplayError::Store);
    }
    Ok(f)
}

/// The `Full` log replay emits into: it keeps the last row `emit` logged.
struct Capture(Option<Event>);

impl FullLog for Capture {
    fn append(&mut self, ev: &Event) {
        self.0 = Some(*ev);
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

/// Folds one logged row through `emit` and returns the row `emit` logged,
/// with replay's rewrites put back (module doc).
fn apply<St: ReplayStore>(
    st: &mut St,
    d: &mut St::Derived,
    cx: &mut Cursor<'_>,
    index: u32,
    row: &Event,
) -> Result<Event, ReplayError> {
    let bad = ReplayError::BadRow { index };
    let tape_err = |err| ReplayError::Chance { index, err };
    // The row names the id it opens; replay takes exactly that one (#486).
    if !frame_row(row) && row.batch == st.regions().header.batch_next {
        next_batch(st).map_err(|err| ReplayError::Emit { index, err })?;
    }
    // A random row's source flag is rewritten below: check the logged one
    // first, so a corrupt nibble is refused, never hashed (#488).
    if matches!(
        row.event_kind(),
        Some(EventKind::Chance | EventKind::Shuffle)
    ) && SourceFlag::from_u8(row.flags()).is_none()
    {
        return Err(bad);
    }
    let mut ev = *row;
    let mut payload: &[u16] = &[];
    // The fields this function rewrote before the emit; only these take the
    // recorded values back, so any other difference reaches the chain hash
    // (F32).
    let (mut own_a, mut own_fc) = (false, false);
    match ev.event_kind() {
        Some(EventKind::Chance) => {
            let purpose = Purpose::from_u8(ev.cause).ok_or(bad)?;
            let got = cx.tape.chance(purpose, ev.a).map_err(tape_err)?;
            if got != ev.b {
                return Err(ReplayError::ChanceValue {
                    index,
                    logged: ev.b,
                    tape: got,
                });
            }
            ev = ev.with_flags(SourceFlag::Tape as u8);
            own_fc = true;
        }
        Some(EventKind::Shuffle) => {
            let r = st.regions();
            let lib = zone::library(ev.seat() as usize);
            let h = zone::header_of(r.index, lib).filter(|_| (ev.seat() as usize) < r.n);
            let len = h.map(|h| r.zones[h].len as usize).ok_or(bad)?;
            let order = cx.order.get_mut(..len).ok_or(bad)?;
            cx.tape.shuffle(order).map_err(tape_err)?;
            payload = order;
            ev = ev.with_flags(SourceFlag::Tape as u8).with_c(0);
            own_fc = true;
        }
        Some(
            EventKind::FramePush
            | EventKind::CeAdd
            | EventKind::TriggerPend
            | EventKind::PendingLki
            | EventKind::TargetLki
            | EventKind::DelayedAdd
            | EventKind::ShieldAdd
            | EventKind::LibraryOrder
            | EventKind::LibraryRandomBottom,
        ) if ev.a != NO_BODY || ev.event_kind() != Some(EventKind::FramePush) => {
            payload = cx.entry::<St>(index, &ev)?;
            if words::payload_at_c(&ev) {
                // The words sit at `c` for `emit`; the logged row keeps its own.
                ev = ev.with_c(0);
                own_fc = true;
            } else {
                ev.a = 0;
                own_a = true;
            }
        }
        _ => {}
    }
    let mut cap = Capture(None);
    emit::<Full, Capture, St>(st, d, &mut cap, &ev, payload).map_err(|err| match err {
        EmitError::Move(err) => ReplayError::Move { index, err },
        EmitError::Undefined(_) | EmitError::Unsupported(_) => ReplayError::Unsupported {
            index,
            kind: row.kind,
        },
        EmitError::Stale(_) | EmitError::BadOperand(_) => bad,
        err => ReplayError::Emit { index, err },
    })?;
    let mut logged = cap.0.ok_or(bad)?;
    if own_a {
        logged.a = row.a;
    }
    if own_fc {
        logged = logged.with_flags(row.flags()).with_c(row.c());
    }
    Ok(logged)
}
