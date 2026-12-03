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
//! `next_batch`: they open no batch whatever `batch_next` is. The chain hash is
//! refolded over the rows `emit` accepted and logged under `Full`, with the
//! fields replay rewrites (a random row's source, a shuffle's and a body's
//! payload offset) put back to their recorded values.

use crate::log::{self, FullRing};
use gx_state::event::emit::{
    NO_BODY, RECORD_WORDS as CE_RECORD_WORDS, SHIELD_WORDS, TRIG_LKI_WORDS, TRIG_RECORD_WORDS,
    ce_scope, frame, pend, record_from_words,
};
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
/// It rolls back with its log (F32): every action, tape word and body word
/// is stamped with the log's tail when it was pushed. Tape and body words are
/// pushed before the row they feed, so a restore to a mark at tail `t` drops
/// every word stamped `t` or later together with the rows. An action is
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
    bodies: Vec<u16>,
    /// Log tail at each push: `[actions, tape, bodies]`, one stamp per entry.
    stamps: [Vec<u64>; 3],
    /// The `Full` journal.
    pub log: FullRing,
    /// Log tail of the first push the record's buffers refused
    /// ([`StagedLog::stage`], a `Chance` row): while `Some`, the record no
    /// longer replays ([`ReplayError::RecordFull`]). Rolling back to a mark
    /// at or before that tail drops the lost row and clears it (CR 733.1,
    /// 734.1). Read it with [`Record::is_lost`].
    lost_at: Option<u64>,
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

/// A [`Record`] buffer is full: the recording stops with a checked error,
/// never a reallocation (sign-off `log.ring`: 0 allocations per transition).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RecordFull;

impl<St: ReplayStore> Record<St> {
    /// An empty recording from `start`. Its allocations, the ring and the
    /// action and tape buffers, all inside `log.ring`, are made here once.
    pub fn new(start: St) -> Self {
        let (actions, tape, bodies, stamps) = {
            gx_alloc::alloc_scope!(log.ring);
            (
                Vec::with_capacity(ACTION_WORDS),
                Vec::with_capacity(TAPE_WORDS),
                Vec::with_capacity(BODY_WORDS),
                [
                    Vec::with_capacity(ACTION_WORDS),
                    Vec::with_capacity(TAPE_WORDS),
                    Vec::with_capacity(BODY_WORDS),
                ],
            )
        };
        Self {
            start,
            actions,
            tape,
            bodies,
            stamps,
            log: FullRing::new(),
            lost_at: None,
        }
    }

    /// Stamps `n` new entries of buffer `which` with the log's tail.
    fn stamp(&mut self, which: usize, n: usize) {
        let t = self.log.len();
        if let Some(v) = self.stamps.get_mut(which) {
            v.extend(core::iter::repeat_n(t, n));
        }
    }

    /// Entries of buffer `which` stamped before `tail`.
    fn kept(&self, which: usize, tail: u64) -> usize {
        self.stamps
            .get(which)
            .map_or(0, |v| v.partition_point(|&s| s < tail))
    }

    /// Restores the log to `mark` and drops every tape and body word pushed
    /// at or after its tail, and every action committed after it (F32,
    /// #487). Clears a loss recorded at or after `mark.ring_tail` (CR 733.1,
    /// 734.1). Refused, changing nothing, when the log refuses the mark.
    pub fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.log.restore(mark)?;
        let t = mark.ring_tail;
        let a = self.kept(0, t.saturating_add(1));
        let (w, b) = (self.kept(1, t), self.kept(2, t));
        self.actions.truncate(a);
        self.tape.truncate(w);
        self.bodies.truncate(b);
        for (v, n) in self.stamps.iter_mut().zip([a, w, b]) {
            v.truncate(n);
        }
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
        self.stamp(0, 1);
        self.actions.push(a);
        Ok(())
    }

    fn push_tape(&mut self, words: &[u32]) -> Result<(), ChanceError> {
        if self.tape.capacity() - self.tape.len() < words.len() {
            return Err(ChanceError::TapeFull);
        }
        self.stamp(1, words.len());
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

    /// Records the body words of a `FramePush` (its payload at `a`), in log
    /// order; a full body buffer is refused, never grown.
    fn push_body(&mut self, words: &[u16]) -> Result<(), RecordFull> {
        if self.bodies.capacity() - self.bodies.len() < words.len() {
            return Err(RecordFull);
        }
        self.stamp(2, words.len());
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
            self.push_body(words).is_ok()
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
            // A `LibraryOrder` reads its payload at `c`, the others at `a`.
            let at = if ev.event_kind() == Some(EventKind::LibraryOrder) {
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

    /// The recorded `FramePush` body words.
    pub fn bodies(&self) -> &[u16] {
        &self.bodies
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
        for v in &mut self.stamps {
            drop(core::mem::take(v));
        }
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
    /// `FramePush` body words left over, or missing, after the last event.
    BodiesLeft { words: u32 },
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
    if rec.log.oldest() != 0 {
        return Err(ReplayError::Overwritten {
            oldest: rec.log.oldest(),
        });
    }
    *st = rec.start;
    *d = <St::Derived as EmitDerived>::ZERO;
    let mut cx = Cursor {
        tape: Tape::new(&rec.tape),
        bodies: &rec.bodies,
        order: [0u16; MAX_SHUFFLE],
    };
    let mut hash = log::SEED;
    let mut index = 0u32;
    for r in rec.log.rows() {
        let logged = apply(st, d, &mut cx, index, &Event::from_bytes(r))?;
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

/// Replay's read positions: the tape, the unread body words and the
/// shuffle buffer.
struct Cursor<'a> {
    tape: Tape<'a>,
    bodies: &'a [u16],
    order: [u16; MAX_SHUFFLE],
}

/// Body words of a `FramePush` row (`c`'s size field, in 8-byte units, less
/// the frame header), as `emit` reads them.
fn body_words(ev: &Event) -> usize {
    (((ev.c() >> 8) & 0xfff) as usize * 8).saturating_sub(frame::HEADER) / 2
}

/// The staged payload words a row reads at its offset `a`, as `emit` reads
/// them, or `None` for a row with none: a `FramePush` body; a `CeAdd`
/// record, and its locked set when its scope names one (`staged` is the
/// payload from `a`); a `TriggerPend` record and its LKI images; a
/// `DelayedAdd` record (REVIEW-main F15).
pub fn payload_words<St: ReplayStore>(ev: &Event, staged: &[u16]) -> Option<usize> {
    match ev.event_kind()? {
        EventKind::FramePush if ev.a != NO_BODY => Some(body_words(ev)),
        EventKind::CeAdd => {
            let locked = record_from_words(staged)
                .and_then(|r| ce_scope::set(r.scope))
                .is_some();
            Some(CE_RECORD_WORDS + if locked { 2 * St::SET_WORDS } else { 0 })
        }
        EventKind::TriggerPend => {
            let lkis = usize::from(ev.cause & pend::SUBJECT_LKI != 0)
                + usize::from(ev.cause & pend::SOURCE_LKI != 0);
            let mut n = TRIG_RECORD_WORDS + lkis * TRIG_LKI_WORDS;
            if ev.cause & pend::GROUP != 0 {
                let count = usize::from(*staged.get(n)?);
                let per = 2 + usize::from(ev.cause & pend::GROUP_LKI != 0) * TRIG_LKI_WORDS;
                n += 1 + count * per;
            }
            Some(n)
        }
        EventKind::PendingLki => Some(TRIG_LKI_WORDS),
        EventKind::TargetLki => Some(TRIG_LKI_WORDS),
        EventKind::DelayedAdd => Some(TRIG_RECORD_WORDS),
        EventKind::ShieldAdd => Some(SHIELD_WORDS),
        // The header word and the slot ids it counts (`staged` starts at it).
        EventKind::LibraryOrder => staged.first().map(|h| 1 + usize::from(h & 0xff)),
        _ => None,
    }
}

/// A control-stack row, emitted without `next_batch` (module doc).
fn frame_row(ev: &Event) -> bool {
    matches!(
        ev.event_kind(),
        Some(
            EventKind::FramePush
                | EventKind::FramePop
                | EventKind::FrameSet
                | EventKind::SetDecision
                | EventKind::ChoiceMade
        )
    )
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
            | EventKind::LibraryOrder,
        ) if ev.a != NO_BODY || ev.event_kind() != Some(EventKind::FramePush) => {
            let n = payload_words::<St>(&ev, cx.bodies).ok_or(bad)?;
            if cx.bodies.len() < n {
                return Err(ReplayError::BodiesLeft {
                    words: cx.bodies.len() as u32,
                });
            }
            let (body, rest) = cx.bodies.split_at(n);
            cx.bodies = rest;
            payload = body;
            if ev.event_kind() == Some(EventKind::LibraryOrder) {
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
