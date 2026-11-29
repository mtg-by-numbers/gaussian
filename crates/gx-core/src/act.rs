//! `gx-core::act`: probe, Replace frame, emit, observe, combat check (D4).
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md)
//! ("Event batches"), [07-replacement.md](../../../docs/hld/07-replacement.md)
//! (phase 1), [08-triggers.md](../../../docs/hld/08-triggers.md) (phases 2
//! and 4); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! [`act`] runs one proposed event batch, a single event included, through
//! the four phases of D4: (1) replace the whole batch (`crate::replace`);
//! (2) look-back observe of every member against the pre-batch state, with
//! an LKI copy of each departing object; (3) `emit` every final member; (4)
//! after-write observe. One batch id, taken when `act` takes the proposal,
//! goes in every row, "instead" children included. At a replacement choice
//! the staged batch moves inline into a `Replace` frame
//! (`control::replace`) and `act` returns [`Acted::Suspended`]: nothing is
//! written before phase 3 except that frame (D2, D7). `emit` stays
//! probe-free (D4).

use gx_state::event::{EmitError, EmitStore, Event, EventKind as K, emit, next_batch};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;
use gx_view::derive::{Buffer, PullCx, Source};

use crate::control::{self, StepError};
use crate::replace::{self, OwnRepl, Phase1, ReplError, Rows};

/// How a batch ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Acted {
    /// Every phase ran.
    Done {
        /// The batch id every row carried.
        batch: u16,
        /// Final members emitted.
        emitted: u16,
        /// `replace::result` bits: modified, instead, skipped, prevented.
        result: u8,
    },
    /// A replacement choice is open: the batch waits in the `Replace` frame
    /// at `frame`, and `step()` poses the decision (07 "Flow").
    Suspended {
        /// The frame's byte offset.
        frame: u16,
        /// The batch id.
        batch: u16,
    },
}

/// Why a batch stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ActError {
    /// Phase 1 failed.
    Replace(ReplError),
    /// Phase 3: `emit` refused row `row`; rows before it stay emitted.
    Emit {
        /// Row index in the final batch.
        row: u16,
        /// The reason.
        err: EmitError,
    },
    /// The batch id could not be taken (the header's mark record).
    Batch(EmitError),
    /// The `Replace` frame could not be pushed.
    Frame(StepError),
}

impl From<ReplError> for ActError {
    fn from(e: ReplError) -> Self {
        Self::Replace(e)
    }
}

/// The observe hook of phases 2 and 4 (08). The trigger agent replaces the
/// bodies with `trig_index` probes and `TriggerPend`; today every member
/// counts as matched and is recorded, so tests can see the phases run.
pub mod observe {
    use core::sync::atomic::{AtomicU32, Ordering};
    use gx_state::event::Event;
    use gx_state::store::d01_store_identity_zones::Slot;

    /// Records kept: the newest [`KEPT`] observations.
    pub const KEPT: usize = 64;

    static LOOK_BACK: AtomicU32 = AtomicU32::new(0);
    static AFTER_WRITE: AtomicU32 = AtomicU32::new(0);
    static LKI: AtomicU32 = AtomicU32::new(0);
    static SEQ: AtomicU32 = AtomicU32::new(0);
    static RECS: [AtomicU32; KEPT] = [const { AtomicU32::new(0) }; KEPT];

    /// Process-wide counts of observed rows.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
    pub struct Counts {
        /// Phase-2 rows.
        pub look_back: u32,
        /// Phase-2 LKI copies taken.
        pub lki: u32,
        /// Phase-4 rows.
        pub after_write: u32,
    }

    /// One observation: phase (2 or 4), event kind byte and batch id.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Rec {
        /// 2 or 4.
        pub phase: u8,
        /// The row's kind byte.
        pub kind: u8,
        /// The row's batch id.
        pub batch: u16,
    }

    fn record(phase: u8, ev: &Event) {
        let i = SEQ.fetch_add(1, Ordering::Relaxed) as usize % KEPT;
        let v = phase as u32 | (ev.kind as u32) << 8 | (ev.batch as u32) << 16;
        if let Some(r) = RECS.get(i) {
            r.store(v, Ordering::Relaxed);
        }
    }

    /// Phase 2: `ev` is about to be emitted; `lki` is the pre-batch copy of
    /// the object it moves, if any (CR 603.10a, 608.2h).
    pub fn look_back(ev: &Event, lki: Option<&Slot>) {
        LOOK_BACK.fetch_add(1, Ordering::Relaxed);
        if lki.is_some() {
            LKI.fetch_add(1, Ordering::Relaxed);
        }
        record(2, ev);
    }

    /// Phase 4: `ev` was emitted.
    pub fn after_write(ev: &Event) {
        AFTER_WRITE.fetch_add(1, Ordering::Relaxed);
        record(4, ev);
    }

    /// The counts so far.
    pub fn counts() -> Counts {
        Counts {
            look_back: LOOK_BACK.load(Ordering::Relaxed),
            lki: LKI.load(Ordering::Relaxed),
            after_write: AFTER_WRITE.load(Ordering::Relaxed),
        }
    }

    /// Observations recorded so far (at most [`KEPT`]).
    pub fn recorded() -> u32 {
        SEQ.load(Ordering::Relaxed)
    }

    /// Observation `seq` (0 = the first since [`reset`]), if still kept.
    pub fn get(seq: u32) -> Option<Rec> {
        let n = recorded();
        if seq >= n || n - seq > KEPT as u32 {
            return None;
        }
        let v = RECS.get(seq as usize % KEPT)?.load(Ordering::Relaxed);
        Some(Rec {
            phase: v as u8,
            kind: (v >> 8) as u8,
            batch: (v >> 16) as u16,
        })
    }

    /// Clears every count and record.
    pub fn reset() {
        for a in [&LOOK_BACK, &AFTER_WRITE, &LKI, &SEQ] {
            a.store(0, Ordering::Relaxed);
        }
    }
}

/// Runs the proposed batch `proposed` through the four phases (D4). `own`
/// are the proposing effect's self-replacements (CR 614.15), applied first.
/// `payload` is the Scratch staging that `Shuffle` rows index (phase 3).
pub fn act<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    proposed: &[Event],
    own: &[OwnRepl],
    payload: &[u16],
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
{
    let batch = next_batch(g).map_err(ActError::Batch)?;
    let mut rows = Rows::EMPTY;
    for ev in proposed {
        let mut ev = *ev;
        ev.batch = batch;
        rows.push(ev)?;
    }
    replace::own_first(g, &mut rows, own)?;
    let at = At {
        batch,
        cursor: 0,
        chosen: None,
    };
    finish::<J, L, G>(g, d, log, pcx, &mut rows, at, payload)
}

/// Where phase 1 resumes: the batch, the row, and the entry the decider chose.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct At {
    /// The batch id.
    pub batch: u16,
    /// The row being replaced.
    pub cursor: usize,
    /// The decider's chosen entry for that row.
    pub chosen: Option<u16>,
}

/// Phase 1 from `cursor` (with the decider's `chosen` entry for that row),
/// then phases 2 to 4, or a suspension at the next choice.
pub(crate) fn finish<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows,
    at: At,
    payload: &[u16],
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
{
    let batch = at.batch;
    match replace::phase1(g, d, pcx, rows, at.cursor, at.chosen)? {
        Phase1::Choose {
            cursor,
            cand,
            decider,
        } => {
            let open = control::replace::Open {
                batch,
                cursor,
                cand,
                decider,
            };
            let frame = control::replace::suspend::<J, L, G>(g, d, log, rows, &open)
                .map_err(ActError::Frame)?;
            Ok(Acted::Suspended { frame, batch })
        }
        Phase1::Done => {
            commit::<J, L, G>(g, d, log, rows, payload)?;
            Ok(Acted::Done {
                batch,
                emitted: rows.n as u16,
                result: rows.result,
            })
        }
    }
}

/// The pre-batch copy of the object `ev` moves (D4 phase 2, D17).
fn lki_of<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> Option<Slot> {
    if ev.event_kind() != Some(K::ZoneMove) {
        return None;
    }
    let r = g.regions();
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))?;
    r.slots.get(si as usize).copied()
}

/// The library's top card now: a `Draw` row names the card it draws when
/// it is emitted, so draws an "instead" added draw in order (CR 121.2).
fn draw_top<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> u32 {
    let r = g.regions();
    let lib = zone::library(seat as usize);
    zone::segment(r.order, r.zones, r.index, lib)
        .first()
        .and_then(|&slot| {
            r.slots.get(slot as usize).map(|s| ObjRef {
                slot,
                incarnation: s.incarnation,
            })
        })
        .map_or(0, ObjRef::to_u32)
}

/// Phases 2 to 4 over the final rows.
fn commit<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &mut Rows,
    payload: &[u16],
) -> Result<(), ActError> {
    for ev in rows.rows() {
        let lki = lki_of(g, ev);
        observe::look_back(ev, lki.as_ref());
    }
    for i in 0..rows.n {
        let Some(row) = rows.ev.get_mut(i) else {
            break;
        };
        if row.event_kind() == Some(K::Draw) {
            let top = draw_top(g, row.seat());
            row.a = top;
        }
        emit::<J, L, G>(g, d, log, row, payload)
            .map_err(|err| ActError::Emit { row: i as u16, err })?;
    }
    for ev in rows.rows() {
        observe::after_write(ev);
    }
    Ok(())
}
