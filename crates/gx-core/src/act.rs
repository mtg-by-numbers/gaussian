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
//! after-write observe. One batch id, the header's next, goes in every row,
//! "instead" children included; it is taken only when a row is emitted or
//! the batch waits in a frame. Phase 3 runs under an undo mark of its own,
//! so it is all or nothing (a savepoint under an
//! open mark, which takes no mark level). At a replacement choice
//! the staged batch moves inline into a `Replace` frame
//! (`control::replace`) and `act` returns [`Acted::Suspended`]: nothing is
//! written before phase 3 except that frame (D2, D7). `emit` stays
//! probe-free (D4).

use gx_state::event::{
    EmitError, EmitStore, Event, EventKind as K, commit_guard, emit, guard, next_batch, undo_guard,
};
use gx_state::journal::MarkOps;
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};
use gx_view::sba_cand::{counter, ty};

use crate::exec::SEAT_LIMIT;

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
    /// Phase 3: `emit` refused row `row`; the whole batch was rolled back.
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
    /// Phase 2 or 4 (observe) stopped: `trig_index` could not be pulled or
    /// a `TriggerPend` was refused (08 "Cost and allocation").
    Trigger(crate::trigger::TrigError),
}

impl From<ReplError> for ActError {
    fn from(e: ReplError) -> Self {
        Self::Replace(e)
    }
}

pub(crate) mod entering;
/// The observe hook of phases 2 and 4 (08). The caller owns the observer,
/// so counts are per game, never process-wide (D17); the trigger agent
/// supplies one that probes `trig_index` and stages `TriggerPend`.
mod listen;

pub mod observe {
    use gx_state::event::Event;
    use gx_state::store::d01_store_identity_zones::Slot;

    /// What phases 2 and 4 tell the trigger side.
    pub trait Observe {
        /// Phase 2: `ev` is about to be emitted; `lki` is the pre-batch copy
        /// of the object it moves, if any (CR 603.10a, 608.2h).
        fn look_back(&mut self, ev: &Event, lki: Option<&Slot>);
        /// Phase 4: `ev` was emitted.
        fn after_write(&mut self, ev: &Event);
    }

    /// The observer that does nothing: zero cost.
    pub struct NoObserve;

    impl Observe for NoObserve {
        fn look_back(&mut self, _: &Event, _: Option<&Slot>) {}
        fn after_write(&mut self, _: &Event) {}
    }

    /// Records kept by [`Recorder`]: the newest [`KEPT`] observations.
    pub const KEPT: usize = 64;

    /// One observation: phase (2 or 4), event kind byte and batch id.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
    pub struct Rec {
        /// 2 or 4.
        pub phase: u8,
        /// The row's kind byte.
        pub kind: u8,
        /// The row's batch id.
        pub batch: u16,
    }

    /// A fixed-size observer that counts rows and keeps the last [`KEPT`]
    /// observations, for tests and tools; one per game.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Recorder {
        /// Phase-2 rows.
        pub look_back: u32,
        /// Phase-2 LKI copies taken.
        pub lki: u32,
        /// Phase-4 rows.
        pub after_write: u32,
        seq: u32,
        recs: [Rec; KEPT],
    }

    impl Recorder {
        /// No observations yet.
        pub const EMPTY: Self = Self {
            look_back: 0,
            lki: 0,
            after_write: 0,
            seq: 0,
            recs: [Rec {
                phase: 0,
                kind: 0,
                batch: 0,
            }; KEPT],
        };

        fn record(&mut self, phase: u8, ev: &Event) {
            if let Some(r) = self.recs.get_mut(self.seq as usize % KEPT) {
                *r = Rec {
                    phase,
                    kind: ev.kind,
                    batch: ev.batch,
                };
            }
            self.seq = self.seq.wrapping_add(1);
        }

        /// Observations recorded so far.
        pub fn recorded(&self) -> u32 {
            self.seq
        }

        /// Observation `seq` (0 = the first), if still kept.
        pub fn get(&self, seq: u32) -> Option<Rec> {
            if seq >= self.seq || self.seq - seq > KEPT as u32 {
                return None;
            }
            self.recs.get(seq as usize % KEPT).copied()
        }
    }

    impl Observe for Recorder {
        fn look_back(&mut self, ev: &Event, lki: Option<&Slot>) {
            self.look_back += 1;
            if lki.is_some() {
                self.lki += 1;
            }
            self.record(2, ev);
        }
        fn after_write(&mut self, ev: &Event) {
            self.after_write += 1;
            self.record(4, ev);
        }
    }
}

/// One proposed batch: its events, the proposing effect's self-replacements
/// (CR 614.15), and the Scratch staging that `Shuffle` rows index (phase 3).
#[derive(Clone, Copy)]
pub struct Proposal<'a> {
    /// The proposed events.
    pub events: &'a [Event],
    /// Self-replacements, applied before any probe.
    pub own: &'a [OwnRepl],
    /// Payload staging.
    pub payload: &'a [u16],
}

/// Runs the proposed batch `proposed` through the four phases (D4). `own`
/// are the proposing effect's self-replacements (CR 614.15), applied first.
/// `payload` is the Scratch staging that `Shuffle` rows index (phase 3).
/// Observes nothing ([`observe::NoObserve`]); see [`act_observed`].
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
    let p = Proposal {
        events: proposed,
        own,
        payload,
    };
    act_observed::<J, L, G, _>(g, d, log, pcx, p, &mut observe::NoObserve)
}

/// [`act`] with observer `obs` for phases 2 and 4. The batch id is the
/// header's next one, taken (`batch_next` moved) only when a row is emitted
/// or the batch waits in a `Replace` frame (F9). A batch whose kinds the
/// index does not hold, with no self-replacement, is emitted straight from
/// `p.events` with no staging copy (07 "Per-event cost").
pub fn act_observed<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    p: Proposal<'_>,
    obs: &mut O,
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    let batch = *g.regions().batch_next;
    let entries = entering::any(g, pcx.prog, p.events); // CR 614.12: own entries stage it
    if p.own.is_empty() && !entries {
        // The no-listener test first, from the index as it stands: a batch
        // whose kinds the last build, plus the slots dirtied since, cannot
        // hear needs no refresh (03 "No listener"; P6).
        let clear = listen::unlistened(&*g, &mut *d, p.events) || {
            let idx = gx_view::repl_index::pull(g, d, &pcx.prog, &mut pcx.work)
                .map_err(|e| ActError::Replace(e.into()))?;
            let (kinds, zq) = (idx.kinds(), idx.zq());
            // Damage always takes phase 1: its results are staged there (07
            // "Damage"). A `ZoneMove` whose class no entry hears is clear too
            // (the probe's own class test), so the 903.9b entries cost a batch
            // only its moves to a hand or a library.
            p.events.iter().all(|e| match e.event_kind() {
                None => true,
                Some(K::DamageDealt) => false,
                Some(K::ZoneMove) if kinds & K::ZoneMove.mask() != 0 => {
                    zq & (1 << crate::replace::zone_class_of(g, e) as u16) == 0
                }
                Some(k) => kinds & k.mask() == 0,
            })
        };
        if clear {
            let run = Run {
                payload: p.payload,
                obs,
            };
            commit::<J, L, G, O>(g, d, log, pcx, p.events, batch, run)?;
            return Ok(Acted::Done {
                batch,
                emitted: p.events.len() as u16,
                result: 0,
            });
        }
    }
    let mut rows = Rows::EMPTY;
    entering::stage(g, d, pcx, &mut rows, (p.events, batch), entries)?;
    if !p.own.is_empty() {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        replace::own_first(g, &d.view(), &mut rows, p.own)?;
    }
    // CR 101.4: the choices of one batch are asked in APNAP order.
    replace::apnap_order(g, d, pcx, &mut rows)?;
    let at = At {
        batch,
        cursor: 0,
        chosen: None,
    };
    let run = Run {
        payload: p.payload,
        obs,
    };
    finish_observed::<J, L, G, O>(g, d, log, pcx, &mut rows, at, run)
}

/// Takes batch id `batch` from the header if it is still the next one (it
/// was peeked, not taken); a batch resumed from its frame took it already.
fn take_batch<G: EmitStore + ?Sized>(g: &mut G, batch: u16) -> Result<(), ActError> {
    if *g.regions().batch_next == batch {
        next_batch(g).map_err(ActError::Batch)?;
    }
    Ok(())
}

/// Phases 2 to 4's companions: the payload staging and the observer.
struct Run<'a, O: ?Sized> {
    payload: &'a [u16],
    obs: &'a mut O,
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
/// then phases 2 to 4, or a suspension at the next choice. Observes nothing.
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
    let run = Run {
        payload,
        obs: &mut observe::NoObserve,
    };
    finish_observed::<J, L, G, observe::NoObserve>(g, d, log, pcx, rows, at, run)
}

fn finish_observed<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows,
    at: At,
    run: Run<'_, O>,
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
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
            take_batch(g, batch)?;
            let frame = control::replace::suspend::<J, L, G>(g, d, log, rows, &open, run.payload)
                .map_err(ActError::Frame)?;
            Ok(Acted::Suspended { frame, batch })
        }
        Phase1::Done => {
            commit::<J, L, G, O>(g, d, log, pcx, rows.rows(), batch, run)?;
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

/// The card row `i` of `rows` draws, known before phase 2 (W4-13): a
/// `Draw` row is the k-th draw of its seat in the batch, so it names the
/// k-th card from the library's top as the batch found it; draws an
/// "instead" added come in order (CR 121.2). Other rows are as proposed.
fn resolved<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event], i: usize, batch: u16) -> Event {
    let ev = rows.get(i).copied().unwrap_or(Event::ZERO);
    let mut row = Event { batch, ..ev };
    if ev.event_kind() == Some(K::Draw) {
        let seat = ev.seat();
        let k = rows
            .get(..i)
            .unwrap_or(&[])
            .iter()
            .filter(|e| e.event_kind() == Some(K::Draw) && e.seat() == seat)
            .count();
        row.a = draw_nth(g, seat, k);
    }
    row
}

/// The `k`-th card from the top of `seat`'s library now, or 0 (empty).
fn draw_nth<G: EmitStore + ?Sized>(g: &mut G, seat: u8, k: usize) -> u32 {
    let r = g.regions();
    let lib = zone::library(seat as usize);
    zone::segment(r.order, r.zones, r.index, lib)
        .get(k)
        .and_then(|&slot| {
            r.slots.get(slot as usize).map(|s| ObjRef {
                slot,
                incarnation: s.incarnation,
            })
        })
        .map_or(0, ObjRef::to_u32)
}

/// Phases 2 to 4 over the final rows, each stamped with `batch` (D4, 08
/// "Flow"). Phase 2 matches the look-back entries of the pre-batch
/// `trig_index` against every member ([`crate::trigger::look_back`]).
/// Phases 3 and 4 are all or nothing: they run under one undo mark of
/// their own (as `emit_batch` does), so a refused row (or a refused
/// `TriggerPend`, phase 3's or phase 4's) rolls back the batch id and every
/// row before it (F9, F23); phase 3's tail emits one `TriggerPend` per
/// phase-2 match, and phase 4 observes the other entries
/// ([`crate::trigger::after_write`]) into the same match list. An empty batch writes nothing and
/// takes no id.
/// Facets whose change can end a combatant's place in combat: types and
/// control (10 "Combat check").
const COMBAT_INPUTS: gx_state::event::facet::FacetSet = gx_state::event::facet::CE
    | gx_state::event::facet::CONTROLLER
    | gx_state::event::facet::CHARS_BASE
    | gx_state::event::facet::ATTACH;

/// [`commit_rows`] with the combat check (10 "Combat check", CR 506.4):
/// while the combatant table is not empty, a batch whose write-set meets
/// [`COMBAT_INPUTS`] pulls `chars` and emits a `RemoveFromCombat` per
/// combatant that left, in the same batch and under its guard, so a stall
/// rolls the whole batch back. Outside combat, or for a batch that changes
/// no type, control or attachment, it costs one compare.
fn commit<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    run: Run<'_, O>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    let combat = crate::control::combat::rows(&*g.regions().combat) != 0
        && rows.iter().any(|e| e.may_write() & COMBAT_INPUTS != 0);
    commit_rows::<J, L, G, O>(g, d, log, pcx, rows, batch, (run, combat))
}

/// The combat check's rows, emitted and observed (phase 4) until `chars`
/// leaves none, inside the batch's guard.
fn leave_combat<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    (batch, payload): (u16, &[u16]),
    matches: &mut crate::trigger::Matches,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    loop {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        let mut out = [Event::ZERO; 16];
        let k = crate::control::combat::removals(g, &d.view(), &mut out);
        let Some(gone) = out.get(..k).filter(|x| !x.is_empty()) else {
            return Ok(());
        };
        emit_rows::<J, L, G>(g, d, log, gone, batch, payload)?;
        crate::trigger::after_write::<J, L, G>(g, d, log, pcx, gone, batch, matches)
            .map_err(ActError::Trigger)?;
    }
}

fn commit_rows<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    (run, combat): (Run<'_, O>, bool),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    if rows.is_empty() {
        return empty_batch::<J, L, G>((g, d, log), batch);
    }
    let stamped = |ev: &Event| Event { batch, ..*ev };
    for i in 0..rows.len() {
        let ev = resolved(g, rows, i, batch);
        let lki = lki_of(g, &ev);
        run.obs.look_back(&ev, lki.as_ref());
    }
    if !combat && listen::unheard(&*g, &mut *d, pcx.prog, rows) {
        quiet::<J, L, G>(g, d, log, rows, batch, run.payload)?;
        for ev in rows {
            run.obs.after_write(&stamped(ev));
        }
        return Ok(());
    }
    let mut matches = crate::trigger::Matches::EMPTY;
    crate::trigger::look_back(g, d, pcx, rows, batch, &mut matches).map_err(ActError::Trigger)?;
    // Phases 3 and 4 under one guard: a refused phase-4 `TriggerPend` rolls
    // the batch back with it, so no batch is committed without its
    // triggers (REVIEW-main F23, W4-12). Phase 4 reuses phase 2's list.
    // Under an open mark the guard is a savepoint and takes no mark level
    // (03 "Savepoints"; F5B1 item 12).
    let m = guard::<J, L, G>(g, log).map_err(|e| ActError::Batch(e.into()))?;
    let res = emit_rows::<J, L, G>(g, d, log, rows, batch, run.payload).and_then(|()| {
        crate::trigger::pend::<J, L, G>(g, d, log, rows, batch, &matches)
            .and_then(|()| {
                crate::trigger::after_write::<J, L, G>(g, d, log, pcx, rows, batch, &mut matches)
            })
            .map_err(ActError::Trigger)
            .and_then(|()| {
                if !combat {
                    return Ok(());
                }
                let at = (batch, run.payload);
                leave_combat::<J, L, G>(g, d, log, pcx, at, &mut matches)
            })
    });
    if let Err(err) = res {
        undo_guard::<J, L, G>(g, d, log, m).map_err(ActError::Batch)?;
        return Err(err);
    }
    commit_guard(g, m).map_err(|e| ActError::Batch(EmitError::Mark(e)))?;
    for ev in rows {
        run.obs.after_write(&stamped(ev));
    }
    Ok(())
}

/// A batch with no row left. One that took its id (a `Replace` batch whose
/// every row was dropped after its choice, CR 614.6, 616.1) names it in an
/// `EmptyBatch` row, so replay takes the ids live play took (#486).
fn empty_batch<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    batch: u16,
) -> Result<(), ActError> {
    let ev = Event::new(K::EmptyBatch, batch);
    let taken = *g.regions().batch_next != batch;
    let r = taken.then(|| emit::<J, L, G>(g, d, log, &ev, &[]));
    r.transpose()
        .map(|_| ())
        .map_err(|err| ActError::Emit { row: 0, err })
}

/// Phase 3 alone, for a batch [`listen::unheard`] cleared. With no mark open one
/// row is emitted before its batch id is taken: `emit` changes nothing on
/// an error, and taking the id journals nothing and cannot fail, so the
/// pair is all or nothing with no guard. Otherwise the batch runs under the
/// guard as [`commit`] runs it. Rows, ids and journal bytes are those of
/// [`commit`] (no phase-2 or phase-4 match, so no `TriggerPend`).
fn quiet<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &[Event],
    batch: u16,
    payload: &[u16],
) -> Result<(), ActError> {
    if let [ev] = rows
        && !g.regions().mb.is_open()
    {
        let mut row = Event { batch, ..*ev };
        if row.event_kind() == Some(K::Draw) {
            row.a = draw_nth(g, row.seat(), 0);
        }
        emit::<J, L, G>(g, d, log, &row, payload).map_err(|err| ActError::Emit { row: 0, err })?;
        return take_batch(g, batch);
    }
    let m = guard::<J, L, G>(g, log).map_err(|e| ActError::Batch(e.into()))?;
    if let Err(err) = emit_rows::<J, L, G>(g, d, log, rows, batch, payload) {
        undo_guard::<J, L, G>(g, d, log, m).map_err(ActError::Batch)?;
        return Err(err);
    }
    commit_guard(g, m).map_err(|e| ActError::Batch(EmitError::Mark(e)))
}

/// The most results one damage row stages (CR 120.3): counters, a
/// deathtouch flag, lost loyalty on a creature planeswalker, and lifelink's
/// life gain.
pub const MAX_RESULTS: usize = 4;

/// Card-type bit of a battle (02-signature `types` bit 1).
const BATTLE: u16 = 1 << 1;

/// The results of final damage row `ev` (07 "Damage"), written to `out`;
/// returns how many, 0 when nothing is dealt (CR 120.8; a recipient that is
/// gone, 400.7, or not a battlefield creature, planeswalker or battle,
/// 120.1a). To a seat: life loss (120.3a). To a planeswalker: loyalty
/// counters removed (120.3c). To a creature: marked damage (120.3e). To a
/// battle: marked damage stands in for 120.3h, which needs a defense counter
/// id. A permanent with no card types (a faceless program) is marked, as
/// before. The source's keywords (02 "Keyword bits") change the results:
/// infect gives a seat poison counters instead of life loss (120.3b) and a
/// creature -1/-1 counters instead of marked damage (120.3d), as wither does
/// to a creature; deathtouch flags the marked damage (`DEATHTOUCHED`, 702.2b,
/// 704.5h); lifelink adds a `GainLife` for the source's controller in the
/// same batch (120.3f, 702.15b). `chars` is the pre-batch view: the batch's
/// damage is simultaneous. A source that has left reads no keywords (its LKI
/// is not consulted yet).
/// The characteristics of departed source `src` as the resolving stack
/// object holds them (the top of the stack; a triggered ability's source
/// LKI row, 08 "Lifetimes"), if it names `src`. Runs only when `src` no
/// longer resolves: one stack read and one LKI row, never a scan.
pub(crate) fn held_source_lki<G: EmitStore + ?Sized>(
    g: &mut G,
    src: u32,
) -> Option<gx_state::store::d06_layers::ChEntry> {
    use gx_state::event::push_ability::{ACTIVATED, LKI_MASK};
    let r = g.regions();
    let top = *zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).first()?;
    let obj = r.slots.get(usize::from(top))?;
    if obj.cast_flags & ACTIVATED != 0 || obj.stack_source != src {
        return None;
    }
    let row = (obj.cast_flags & LKI_MASK).checked_sub(1)?;
    let l = r.lki.get(usize::from(row)).filter(|l| l.old == src)?;
    Some(chars::from_bytes(&l.chars_copy))
}

pub(crate) fn damage_results<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    ev: &Event,
    out: &mut [Event; MAX_RESULTS],
) -> Result<usize, ReplError>
where
    G::Derived: Buffer,
{
    let (src, to, n) = (ev.a, ev.b, ev.c());
    if n == 0 {
        return Ok(0);
    }
    pcx.pull(&*g, d, ViewId::Chars)?;
    let (kw, src_ctl) = {
        let ss = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(src));
        let live = ss.and_then(|x| chars::get(&d.view(), x as usize));
        // A source that has left reads its last known information (CR
        // 608.2h, 113.7a): the LKI row the resolving stack object holds.
        live.or_else(|| held_source_lki(g, src))
            .map_or((0, None), |e| (chars::keywords(&e), Some(e.controller())))
    };
    let life = (kw & chars::kw::LIFELINK != 0)
        .then_some(src_ctl)
        .flatten()
        .map(|c| Event::gain_life(ev.batch, c, n, src));
    if to < SEAT_LIMIT {
        // A seat of the game that has not left (CR 800.4a).
        let r = g.regions();
        // `n_seats` 0 (or past the layout) counts the layout's N, as
        // `Ctx::seats` does (REVIEW-main-c078104 F22).
        let seats = r
            .seat_fields
            .first()
            .map(|&k| usize::from(k))
            .filter(|k| (1..=r.n).contains(k))
            .unwrap_or(r.n);
        let left = r
            .seat_fields
            .get(core::mem::offset_of!(
                gx_state::store::d13_multiplayer::SeatHeader,
                left
            ))
            .copied()
            .unwrap_or(0);
        if to as usize >= seats || left & (1 << (to & 7)) != 0 {
            return Ok(0);
        }
        let hit = if kw & chars::kw::INFECT != 0 {
            Event::new(K::AddCounters, ev.batch)
                .with_seat(to as u8)
                .with_c(u32::from(gx_state::event::counter::POISON) | n.min(0xFFFF) << 8)
        } else {
            Event::lose_life(ev.batch, to as u8, n, src)
        };
        let mut k = 0;
        for e in [Some(hit), life].into_iter().flatten() {
            if let Some(o) = out.get_mut(k) {
                *o = e;
                k += 1;
            }
        }
        return Ok(k);
    }
    let (bf, si) = {
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        (bf, gx_state::store::resolve(r.slots, ObjRef::from_u32(to)))
    };
    let Some(si) = si.map(|s| s as usize) else {
        return Ok(0);
    };
    // A phased-out permanent is treated as though it does not exist (CR
    // 702.26b): it is dealt nothing (REVIEW-main F21).
    let gone = |s: &Slot| s.zone != bf || s.status & zone::status::PHASED_OUT != 0;
    if g.regions().slots.get(si).is_none_or(gone) {
        return Ok(0);
    }
    let t = chars::get(&d.view(), si).map_or(0, |e| chars::types(&e));
    let mut k = 0;
    let mut put = |e: Event| {
        if let Some(o) = out.get_mut(k) {
            *o = e;
            k += 1;
        }
    };
    let minus = kw & (chars::kw::INFECT | chars::kw::WITHER) != 0;
    if t & ty::CREATURE != 0 && minus {
        let c = u32::from(counter::MINUS_ONE) | n.min(0xFFFF) << 8;
        put(Event::new(K::AddCounters, ev.batch).with_a(to).with_c(c));
        // Deathtouch still counts when the damage is dealt as counters (CR
        // 702.2b, 704.5h): a zero-damage mark that only flags it.
        if kw & chars::kw::DEATHTOUCH != 0 {
            put(Event::new(K::MarkDamage, ev.batch)
                .with_a(to)
                .with_b(src)
                .with_flags(1));
        }
    } else if t == 0 || t & ty::CREATURE != 0 {
        let dt = u8::from(kw & chars::kw::DEATHTOUCH != 0);
        put(Event::new(K::MarkDamage, ev.batch)
            .with_a(to)
            .with_b(src)
            .with_c(n)
            .with_flags(dt));
    }
    if t & (ty::PLANESWALKER | BATTLE) != 0 {
        let id = counter::LOYALTY + u8::from(t & BATTLE != 0);
        let c = u32::from(id) | n.min(0xFFFF) << 8;
        put(Event::new(K::RemoveCounters, ev.batch).with_a(to).with_c(c));
    }
    // A permanent that cannot be dealt damage is dealt none (CR 120.1a):
    // no result, so no lifelink gain and no `DamageDealt` (120.8; F5).
    let dealt = t == 0 || t & (ty::CREATURE | BATTLE | ty::PLANESWALKER) != 0;
    if dealt && let Some(e) = life {
        put(e);
    }
    Ok(k)
}

/// Phase 3: takes the batch id, then emits every row in order.
fn emit_rows<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &[Event],
    batch: u16,
    payload: &[u16],
) -> Result<(), ActError> {
    take_batch(g, batch)?;
    for (i, ev) in rows.iter().enumerate() {
        // The current top is the k-th card phase 2 named ([`resolved`]):
        // the batch's earlier draws took the k cards above it.
        let mut row = Event { batch, ..*ev };
        if row.event_kind() == Some(K::Draw) {
            row.a = draw_nth(g, row.seat(), 0);
        }
        emit::<J, L, G>(g, d, log, &row, payload)
            .map_err(|err| ActError::Emit { row: i as u16, err })?;
    }
    Ok(())
}
