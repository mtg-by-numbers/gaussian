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
//! Applied kinds, until `emit` lands and replay goes through it:
//!
//! | Kind | Fold |
//! |---|---|
//! | `ZoneMove` | `a` is the moved object's `ObjRef`; `c` is [`encode_move`]'s `to | pos << 8`; `from` is the object's zone now; every cause but `Create` (whose physical fields are not in the row) |
//! | `Draw` | the seat's top library card to its hand (CR 121.1, 704.5b) |
//! | `Chance` | the tape's next result for (`cause` purpose, `a` bound) must equal `b` |
//!
//! Any other kind stops the replay with [`ReplayError::Unsupported`].

use crate::log::{self, FullRing};
use gx_state::event::{Event, EventKind, Purpose};
use gx_state::rng::{ChanceError, ChanceSource, MAX_SHUFFLE, Recorder, Tape};
use gx_state::store::{ObjRef, n4, n8};
use gx_state::zone::{Cause, MoveError, Pos};

/// `ZoneMove`'s `c` position half meaning "bottom".
pub const POS_BOTTOM: u16 = 0xFFFF;

/// Packs a `ZoneMove`'s destination into its 24-bit `c`: the zone in the low
/// byte, the position in the high 16 bits (0 the top, `n` that many objects
/// above it, [`POS_BOTTOM`] the bottom).
pub const fn encode_move(to: u8, pos: Pos) -> u32 {
    let p = match pos {
        Pos::Top => 0,
        Pos::Bottom => POS_BOTTOM,
        Pos::FromTop(n) => n,
    };
    to as u32 | (p as u32) << 8
}

/// Unpacks [`encode_move`].
pub const fn decode_move(c: u32) -> (u8, Pos) {
    let p = (c >> 8) as u16;
    let pos = match p {
        0 => Pos::Top,
        POS_BOTTOM => Pos::Bottom,
        n => Pos::FromTop(n),
    };
    ((c & 0xFF) as u8, pos)
}

/// The `ZoneMove` cause with this byte.
pub const fn cause_from_u8(v: u8) -> Option<Cause> {
    Some(match v {
        0 => Cause::Effect,
        1 => Cause::Destroy,
        2 => Cause::Sacrifice,
        3 => Cause::Exile,
        4 => Cause::Discard,
        5 => Cause::Mill,
        6 => Cause::Counter,
        7 => Cause::Resolve,
        8 => Cause::Play,
        9 => Cause::Cost,
        10 => Cause::Sba,
        11 => Cause::Leave,
        12 => Cause::Create,
        13 => Cause::Cease,
        14 => Cause::Meld,
        _ => return None,
    })
}

/// The store operations a replay folds through: one impl per seat-count layout.
pub trait ReplayStore: Copy + PartialEq {
    /// Resolves an object reference (CR 400.7).
    fn resolve(&self, r: ObjRef) -> Option<u16>;
    /// The zone byte of `slot`.
    fn zone_of(&self, slot: u16) -> u8;
    /// The store-side `ZoneMove` fold.
    fn zone_move(
        &mut self,
        slot: u16,
        from: u8,
        to: u8,
        pos: Pos,
        cause: Cause,
    ) -> Result<ObjRef, MoveError>;
    /// The `Draw` fold.
    fn draw(&mut self, seat: usize) -> Result<Option<ObjRef>, MoveError>;
}

macro_rules! replay_store {
    ($m:ident) => {
        impl ReplayStore for $m::Store {
            fn resolve(&self, r: ObjRef) -> Option<u16> {
                $m::Store::resolve(self, r)
            }
            fn zone_of(&self, slot: u16) -> u8 {
                self.slots[slot as usize].zone
            }
            fn zone_move(
                &mut self,
                slot: u16,
                from: u8,
                to: u8,
                pos: Pos,
                cause: Cause,
            ) -> Result<ObjRef, MoveError> {
                $m::Store::zone_move(self, slot, from, to, pos, cause)
            }
            fn draw(&mut self, seat: usize) -> Result<Option<ObjRef>, MoveError> {
                $m::Store::draw(self, seat)
            }
        }
    };
}

replay_store!(n4);
replay_store!(n8);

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

impl<St: ReplayStore> Record<St> {
    /// An empty recording from `start`; allocates nothing.
    pub fn new(start: St) -> Self {
        Self {
            start,
            actions: Vec::new(),
            tape: Vec::new(),
            log: FullRing::new(),
        }
    }

    /// Appends one action word (opaque until D22's intent schema).
    pub fn push_action(&mut self, a: u32) {
        gx_alloc::alloc_scope!(log.ring);
        self.actions.push(a);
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
        gx_alloc::alloc_scope!(log.ring);
        self.tape.extend_from_slice(r.words());
        Ok(())
    }

    /// Records a `Shuffle` order in the tape encoding of `gx_state::rng`.
    pub fn push_shuffle(&mut self, order: &[u16]) -> Result<(), ChanceError> {
        let mut buf = [0u32; MAX_SHUFFLE + 2];
        let mut r = Recorder::new(&mut buf);
        r.shuffle(order)?;
        gx_alloc::alloc_scope!(log.ring);
        self.tape.extend_from_slice(r.words());
        Ok(())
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
    /// Random results left on the tape after the last event.
    TapeLeft { draws: u32 },
    /// The refolded chain hash differs from the recording's.
    Hash { recorded: u64, replayed: u64 },
    /// The final store differs from the expected one.
    Store,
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

/// Re-applies every logged event of `rec` to a copy of its start, with random
/// results from its tape and no seed. Allocates nothing.
pub fn replay<St: ReplayStore>(rec: &Record<St>) -> Result<Replayed<St>, ReplayError> {
    let mut st = rec.start;
    let mut tape = Tape::new(&rec.tape);
    let mut hash = log::SEED;
    let mut index = 0u32;
    for row in rec.log.rows() {
        apply(&mut st, &mut tape, index, &Event::from_bytes(row))?;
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
/// final store against `expected`.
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
    if r.store != *expected {
        return Err(ReplayError::Store);
    }
    Ok(r)
}

fn apply<St: ReplayStore>(
    st: &mut St,
    tape: &mut Tape<'_>,
    index: u32,
    ev: &Event,
) -> Result<(), ReplayError> {
    let mv = |err| ReplayError::Move { index, err };
    match ev.event_kind() {
        Some(EventKind::ZoneMove) => {
            let cause = cause_from_u8(ev.cause).ok_or(ReplayError::BadRow { index })?;
            if cause == Cause::Create {
                return Err(ReplayError::Unsupported {
                    index,
                    kind: ev.kind,
                });
            }
            let slot = st
                .resolve(ObjRef::from_u32(ev.a))
                .ok_or(ReplayError::BadRow { index })?;
            let (to, pos) = decode_move(ev.c());
            let from = st.zone_of(slot);
            st.zone_move(slot, from, to, pos, cause).map_err(mv)?;
        }
        Some(EventKind::Draw) => {
            st.draw(ev.seat() as usize).map_err(mv)?;
        }
        Some(EventKind::Chance) => {
            let purpose = Purpose::from_u8(ev.cause).ok_or(ReplayError::BadRow { index })?;
            let got = tape
                .chance(purpose, ev.a)
                .map_err(|err| ReplayError::Chance { index, err })?;
            if got != ev.b {
                return Err(ReplayError::ChanceValue {
                    index,
                    logged: ev.b,
                    tape: got,
                });
            }
        }
        _ => {
            return Err(ReplayError::Unsupported {
                index,
                kind: ev.kind,
            });
        }
    }
    Ok(())
}
