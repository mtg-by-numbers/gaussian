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

use gx_state::event::emit::kind_of;
use gx_state::event::{
    EmitError, EmitStore, Event, EventKind as K, commit_guard, guard, next_batch, undo_guard,
};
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

mod combat_skip;
pub mod echo;
pub(crate) mod entering;
mod listen;
pub(crate) mod lki;
mod quiet;
pub mod shuffle;
mod tally;
mod toxic;
use quiet::{blockers_fell, emit_rows, empty_batch, leave_combat, quiet};
use shuffle::{Pay, ShuffleSource};
pub mod observe;

pub(crate) use lki::{
    ability_source_lki, held_lki, held_lki_counters, held_lki_owner, lki_card_slot,
    pending_source_lki,
};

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
    act_shuffled::<J, L, G, O>(g, d, log, pcx, (p, None), obs)
}

/// [`act_observed`] with the chance source `shuf` a library-joining
/// replacement draws its shuffle from ([`shuffle`]; `None` leaves the draw to
/// the store's own generator).
pub fn act_shuffled<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    (p, shuf): (Proposal<'_>, Option<&dyn ShuffleSource>),
    obs: &mut O,
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    let batch = g.regions().header.batch_next;
    let scan = entering::any(g, pcx.prog, p.events); // CR 614.12, 111.8: own entries, grants or stranded tokens stage it
    if p.own.is_empty() && !scan.any() {
        // The no-listener test first, from the index as it stands: a batch
        // whose kinds the last build, plus the slots dirtied since, cannot
        // hear needs no refresh (03 "No listener"; P6).
        let clear = listen::unlistened(&*g, &mut *d, &pcx.prog, p.events) || {
            let idx = gx_view::repl_index::pull(g, d, &pcx.prog, &mut pcx.work)
                .map_err(|e| ActError::Replace(e.into()))?;
            let (kinds, zq) = (idx.kinds(), idx.zq());
            // Damage always takes phase 1: its results are staged there (07
            // "Damage"). A `ZoneMove` whose class no entry hears is clear too
            // (the probe's own class test), so the 903.9b entries cost a batch
            // only its moves to a hand or a library.
            p.events.iter().all(|e| match kind_of(e.kind) {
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
                phase1: false,
                shuf,
            };
            commit::<J, L, G, O>(g, d, log, pcx, p.events, batch, run)?;
            return Ok(Acted::Done {
                batch,
                emitted: p.events.len() as u16,
                result: 0,
            });
        }
    }
    let mut rows = replace::take_rows(&mut pcx.work)?;
    let out = phase1_with::<J, L, G, O>(g, d, log, pcx, &mut rows, (p, batch, scan, shuf), obs);
    pcx.work.put_repl(rows.into_buf());
    out
}

fn phase1_with<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (p, batch, scan, shuf): (
        Proposal<'_>,
        u16,
        entering::Scan,
        Option<&dyn ShuffleSource>,
    ),
    obs: &mut O,
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    let choosing = entering::stage(g, d, pcx, rows, (p.events, batch), scan)?;
    if !p.own.is_empty() {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        replace::own_first(g, &d.view(), rows, p.own)?;
    }
    // CR 101.4: the choices of one batch are asked in APNAP order.
    replace::apnap_order(g, d, pcx, rows)?;
    let run = Run {
        payload: p.payload,
        obs,
        phase1: true,
        shuf,
    };
    finish_observed::<J, L, G, O>(g, d, log, pcx, rows, (batch, choosing), run)
}

/// Takes batch id `batch` from the header if it is still the next one (it
/// was peeked, not taken); a batch resumed from its frame took it already.
fn take_batch<G: EmitStore + ?Sized>(g: &mut G, batch: u16) -> Result<(), ActError> {
    if g.regions().header.batch_next == batch {
        next_batch(g).map_err(ActError::Batch)?;
    }
    Ok(())
}

/// Phases 2 to 4's companions: the payload staging, the observer, and whether
/// the batch ran phase 1 (only those batches can hold `DamageDealt`).
struct Run<'a, O: ?Sized> {
    payload: &'a [u16],
    obs: &'a mut O,
    phase1: bool,
    shuf: Option<&'a dyn ShuffleSource>,
}

/// Where phase 1 resumes: the batch, the row, and the entry the decider chose.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct At {
    /// The batch id.
    pub batch: u16,
    /// The row being replaced.
    pub cursor: usize,
    /// The decider's chosen entry (and optional shield split amount) for that row.
    pub chosen: Option<replace::Chosen>,
}

/// Phases 2 to 4 on a batch whose phase 1 already finished (resumed from a
/// `Replace` frame). Observes nothing.
pub(crate) fn commit_done<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &Rows<'_>,
    batch: u16,
    (payload, shuf): (&[u16], Option<&dyn ShuffleSource>),
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
{
    let run = Run {
        payload,
        obs: &mut observe::NoObserve,
        phase1: true,
        shuf,
    };
    commit::<J, L, G, observe::NoObserve>(g, d, log, pcx, rows.rows(), batch, run)?;
    Ok(Acted::Done {
        batch,
        emitted: rows.n as u16,
        result: rows.result,
    })
}

fn finish_observed<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (batch, choosing): (u16, bool),
    run: Run<'_, O>,
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    // CR 702.155b, 614.12: a read-ahead Saga's chosen number is made before
    // the replacements of the counters it enters with modify it, so the
    // question comes before phase 1 runs on the batch.
    if choosing
        && !gx_state::mutant::on("read-ahead-asked-after-replacements")
        && rows.rows().iter().any(entering::chosen::ahead_pending)
    {
        take_batch(g, batch)?;
        let frame = control::replace::suspend_ahead::<J, L, G>(g, d, log, rows, batch, run.payload)
            .map_err(ActError::Frame)?;
        return Ok(Acted::Suspended { frame, batch });
    }
    match replace::phase1(g, d, pcx, rows, 0, None)? {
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
            // CR 614.1c, 614.12, 614.17c, 607.2: "as this enters, choose ..."
            // is posed only for moves that survived phase 1 onto the
            // battlefield, and before phases 2 to 4 write the batch.
            if choosing && rows.rows().iter().any(entering::chosen::pending) {
                take_batch(g, batch)?;
                let frame =
                    control::replace::suspend_entry::<J, L, G>(g, d, log, rows, batch, run.payload)
                        .map_err(ActError::Frame)?;
                return Ok(Acted::Suspended { frame, batch });
            }
            commit::<J, L, G, O>(g, d, log, pcx, rows.rows(), batch, run)?;
            Ok(Acted::Done {
                batch,
                emitted: rows.n as u16,
                result: rows.result,
            })
        }
    }
}

/// The card row `i` of `rows` draws, known before phase 2 (W4-13): a
/// `Draw` row is the k-th draw of its seat in the batch, so it names the
/// k-th card from the library's top as the batch found it; draws an
/// "instead" added come in order (CR 121.2). Other rows are as proposed.
pub(crate) fn resolved<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    i: usize,
    batch: u16,
) -> Event {
    let ev = rows.get(i).copied().unwrap_or(Event::ZERO);
    let mut row = Event { batch, ..ev };
    if kind_of(ev.kind) == Some(K::Draw) {
        let seat = ev.seat();
        let k = rows
            .get(..i)
            .unwrap_or(&[])
            .iter()
            .filter(|e| kind_of(e.kind) == Some(K::Draw) && e.seat() == seat)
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
/// control, attachment, phasing (10 "Combat check", CR 506.4, 702.26b).
const COMBAT_INPUTS: gx_state::event::facet::FacetSet = gx_state::event::facet::CE
    | gx_state::event::facet::CONTROLLER
    | gx_state::event::facet::CHARS_BASE
    | gx_state::event::facet::ATTACH
    | gx_state::event::facet::PHASING;

/// [`commit_rows`] with the combat check (10 "Combat check", CR 506.4):
/// while the combatant table is not empty, a batch whose write-set meets
/// [`COMBAT_INPUTS`] pulls `chars` and emits a `RemoveFromCombat` per
/// combatant that left, in the same batch and under its guard, so a stall
/// rolls the whole batch back. Outside combat, or for a batch that changes
/// no type, control or attachment, it costs one compare; a batch of moves
/// outside play skips it too ([`combat_skip`], #394).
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
        && rows.iter().any(|e| e.may_write() & COMBAT_INPUTS != 0)
        && !combat_skip::cannot_touch_combat(g, pcx.prog, rows);
    let pre = tally::scan(g, d, pcx, rows)?;
    commit_rows::<J, L, G, O>(g, d, log, pcx, rows, batch, (run, combat, &pre))
}

fn commit_rows<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    (run, combat, pre): (Run<'_, O>, bool, &tally::Pre),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    if rows.is_empty() {
        return empty_batch::<J, L, G>((g, d, log), batch);
    }
    if lki::watching(g, rows) {
        return lki::with_snapshots(g, d, pcx, rows, |g, d, pcx, snaps| {
            commit_body::<J, L, G, O>(g, d, log, pcx, rows, batch, (run, combat, snaps, pre))
        });
    }
    commit_body::<J, L, G, O>(
        g,
        d,
        log,
        pcx,
        rows,
        batch,
        (run, combat, lki::Snaps::EMPTY, pre),
    )
}

fn commit_body<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    (run, combat, snaps, pre): (Run<'_, O>, bool, lki::Snaps<'_>, &tally::Pre),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    let stamped = |ev: &Event| Event { batch, ..*ev };
    let pay = Pay {
        words: run.payload,
        shuf: run.shuf,
    };
    for i in 0..rows.len() {
        let ev = resolved(g, rows, i, batch);
        let lki = lki::lki_of(g, &ev);
        run.obs.look_back(&ev, lki.as_ref());
    }
    let inherent_dmg = (run.phase1 || crate::trigger::inherent::ring_active(g))
        && crate::trigger::inherent::has_combat_damage(g, rows);
    let siege_rem = crate::trigger::siege::has_defense_removal(pcx.prog, rows);
    // CR 715.2b: a Saga's lore rows are one per object per batch.
    if pcx.prog.has_sagas() {
        crate::trigger::program::chapter::one_lore_row_each(rows).map_err(ActError::Trigger)?;
    }
    if !combat
        && !crate::trigger::suspend::any(pcx.prog, rows)
        && !inherent_dmg
        && !siege_rem
        && !crate::trigger::madness::any(pcx.prog, rows)
        && snaps.is_empty()
        && listen::unheard(&*g, &mut *d, pcx.prog, rows)
    {
        quiet::<J, L, G>((g, d, log, pcx), rows, batch, (pay, pre))?;
        for ev in rows {
            run.obs.after_write(&stamped(ev));
        }
        return Ok(());
    }
    let siege_watch = if siege_rem {
        Some(crate::trigger::siege::watch_batch_cold(g, d, pcx, rows).map_err(ActError::Trigger)?)
    } else {
        None
    };
    let mut matches = crate::trigger::Matches::new();
    let any_attached = crate::trigger::look_back(g, d, pcx, rows, batch, &mut matches)
        .map_err(ActError::Trigger)?;
    let flags = (combat, inherent_dmg, siege_watch.as_ref());
    if any_attached && !matches.as_slice().is_empty() {
        lki::with_hosts(g, rows, |g, hosts| {
            commit_phases::<J, L, G>(
                (g, d, log, pcx),
                (rows, hosts, batch),
                (pay, snaps, pre),
                flags,
                &mut matches,
            )
        })?;
    } else {
        commit_phases::<J, L, G>(
            (g, d, log, pcx),
            (rows, &[], batch),
            (pay, snaps, pre),
            flags,
            &mut matches,
        )?;
    }
    for ev in rows {
        run.obs.after_write(&stamped(ev));
    }
    Ok(())
}

/// Phases 3 and 4 under one undo guard: a refused row or phase-4 `TriggerPend`
/// rolls the batch back with it (W4-12; 03 "Savepoints").
fn commit_phases<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    (rows, hosts, batch): (&[Event], &[u32], u16),
    (pay, snaps, pre): (Pay<'_>, lki::Snaps<'_>, &tally::Pre),
    (combat, inherent_dmg, siege_watch): (bool, bool, Option<&crate::trigger::siege::SiegeWatch>),
    matches: &mut crate::trigger::Matches,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let m = guard::<J, L, G>(g, log).map_err(|e| ActError::Batch(e.into()))?;
    let res = (|| -> Result<(), ActError> {
        // CR 509.3e: the blocker counts before the batch writes.
        let counts = if combat {
            crate::control::combat::count::Counts::take(g)
        } else {
            crate::control::combat::count::Counts::NONE
        };
        if !snaps.is_empty() {
            take_batch(g, batch)?;
            lki::emit_snaps::<J, L, G>(g, d, log, snaps, batch)?;
        }
        emit_rows::<J, L, G>(g, d, log, rows, batch, pay)?;
        tally::write::<J, L, G>((g, d, log, pcx), rows, batch, pre)?;
        let tri = (|| -> Result<(), crate::trigger::TrigError> {
            crate::trigger::pend::<J, L, G>(g, d, log, (rows, hosts), batch, matches)?;
            // Phase 4 with no pull when only the rows were written since
            // phase 2's pull and no refresh could hear them (`after_unheard`).
            let unheard = snaps.is_empty()
                && matches.as_slice().is_empty()
                && !pcx.prog.has_ascend()
                && listen::after_unheard(&*d, rows, matches.fresh());
            if !unheard {
                crate::trigger::after_write::<J, L, G>(
                    g,
                    d,
                    log,
                    pcx,
                    (rows, hosts),
                    batch,
                    matches,
                )?;
            }
            if inherent_dmg {
                crate::trigger::inherent::combat_damage::<J, L, G>(
                    g, d, log, pcx.prog, rows, batch,
                )?;
            }
            crate::trigger::suspend::pend_last::<J, L, G>(g, d, log, pcx.prog, (rows, batch))?;
            if let Some(watch) = siege_watch.filter(|w| w.any()) {
                crate::trigger::siege::pend_defeated::<J, L, G>(g, d, log, watch, batch)?;
            }
            crate::trigger::madness::pend_exiled::<J, L, G>(g, d, log, pcx.prog, (rows, batch))?;
            Ok(())
        })();
        tri.map_err(ActError::Trigger)?;
        if combat {
            leave_combat::<J, L, G>(g, d, log, pcx, (batch, pay), matches)?;
            blockers_fell::<J, L, G>((g, d, log, pcx), (rows, batch, pay), (&counts, matches))?;
        }
        Ok(())
    })();
    if let Err(err) = res {
        undo_guard::<J, L, G>(g, d, log, m).map_err(ActError::Batch)?;
        return Err(err);
    }
    commit_guard::<J, L, G>(g, log, m).map_err(|e| ActError::Batch(EmitError::Mark(e)))
}

/// The most results one damage row stages (CR 120.3): counters, a
/// deathtouch flag, lost loyalty on a creature planeswalker, lifelink's
/// life gain, and the per-turn combat-damage seat record (D-M1S-1).
pub const MAX_RESULTS: usize = 5;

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
/// damage is simultaneous. A departed source reads its last known
/// information held by the resolving stack ability (CR 113.7a, 608.2h).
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
    let src_slot =
        gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(src)).map(usize::from);
    let src_ch = {
        let live = src_slot.and_then(|x| chars::get(&d.view(), x));
        // A source that has left reads its last known information (CR
        // 608.2h, 113.7a, 400.7): the LKI row the resolving stack object holds,
        // an event-group member's, or a departed target's.
        live.or_else(|| (src != 0).then(|| held_lki(g, None, src)).flatten())
    };
    let (kw, src_ctl) = src_ch.map_or((0, None), |e| (chars::keywords(&e), Some(e.controller())));
    if to < SEAT_LIMIT {
        return toxic::seat_results(g, d, pcx, ev, src_ch.as_ref(), kw, out);
    }
    let life = (kw & chars::kw::LIFELINK != 0)
        .then_some(src_ctl)
        .flatten()
        .map(|c| Event::gain_life(ev.batch, c, n, src));
    let (bf, si) = {
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        (bf, gx_state::store::resolve(r.slots, ObjRef::from_u32(to)))
    };
    let Some(si) = si.map(|s| s as usize) else {
        return Ok(0);
    };
    // A phased-out permanent is treated as though it does not exist (CR
    // 702.26b): it is dealt nothing.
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
        let c = u32::from(counter::LOYALTY + u8::from(t & BATTLE != 0)) | n.min(0xFFFF) << 8;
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
