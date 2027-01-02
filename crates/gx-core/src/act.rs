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
        /// `replace::result` bits so far.
        result: u8,
    },
}

impl Acted {
    /// The batch of `rows` waits in, or under, the frame at `frame`.
    pub(crate) const fn waits(rows: &Rows<'_>, frame: u16, batch: u16) -> Self {
        Self::Suspended {
            frame,
            batch,
            result: rows.result,
        }
    }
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

pub(crate) mod acts_on;
mod combat_skip;
mod commit;
mod counters_put;
pub(crate) mod delayed_source;
pub mod echo;
pub(crate) mod entering;
pub(crate) mod gone_token;
mod hand_known;
pub(crate) mod joins;
mod lapse;
mod left_copy;
pub(crate) mod left_types;
mod listen;
pub(crate) mod lki;
mod patch_hold;
pub(crate) mod placed;
mod points;
mod quiet;
pub mod shuffle;
mod tally;
pub(crate) mod while_over;
pub(crate) use tally::attack_flags;
pub(crate) mod toxic;
use commit::{commit, commit_held};
use shuffle::ShuffleSource;
pub(crate) use toxic::damage_to_leaver;
pub mod observe;

pub(crate) use lki::{
    ability_source_lki, group_lki_row, held_lki, held_lki_attached, held_lki_cells,
    held_lki_counters, held_lki_owner, held_lki_stickers, held_spell, held_spell_row, held_spell_x,
    lki_card_slot, lki_is_free, pending_source_lki,
};

/// A collecting set member's last-known image (CR 608.2h, 400.7j): see
/// `act::lki::set`.
pub use lki::moved_lki;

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
    act_shuffled_with::<J, L, G, O>(g, d, log, pcx, (p, shuf, false, None), obs)
}

/// [`act_shuffled`] with `no_abilities`: when true, entering permanents in this
/// batch lose all abilities as they enter (CR 614.12, 613.1f, 611.2e), so their
/// own entry modifiers are suppressed. `goes_on` is the id of an earlier batch these rows are more of (one
/// event too large for the staged rows, CR 608.2e), `None` for an event of its own.
pub(crate) fn act_shuffled_with<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    (p, shuf, no_abilities, goes_on): (Proposal<'_>, Option<&dyn ShuffleSource>, bool, Option<u16>),
    obs: &mut O,
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    let batch = goes_on.unwrap_or(g.regions().header.batch_next);
    let mut order = false;
    let mut scan = if p.events.iter().any(|e| {
        e.kind == K::ZoneMove as u8
            || e.kind == K::TurnFaceDown as u8
            || (entering::turn::is_turn(e) && pcx.prog.has_turn_entries())
    }) {
        order = control::replace::tucked::any(g, p.events);
        entering::any(g, pcx.prog, (p.events, p.events))
    } else {
        entering::Scan::default()
    };
    if no_abilities && scan.has_entries() {
        scan = scan.with_no_abilities();
    }
    if p.own.is_empty() && !scan.any() && !order {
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
            if let Some(frame) = commit::<J, L, G, O>(g, d, log, pcx, p.events, batch, run)? {
                return Ok(Acted::Suspended {
                    frame,
                    batch,
                    result: 0,
                });
            }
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
    let choosing = if scan.any() {
        entering::stage(g, d, pcx, rows, (p.events, p.payload, batch), scan)?
    } else {
        for ev in p.events {
            rows.push(Event { batch, ..*ev })?;
        }
        false
    };
    if !p.payload.is_empty() && p.events.iter().any(|e| e.kind == K::PatchAdd as u8) {
        rows.result |= replace::result::HAS_PATCH;
    }
    if !p.payload.is_empty() {
        rows.read_effects(pcx.prog, p.payload);
    }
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
    rows: &mut Rows<'_>,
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
    replace::rider::unlink(rows);
    let asked = commit_held::<J, L, G, observe::NoObserve>(g, d, log, pcx, rows, batch, run)?;
    if let Some(frame) = asked {
        return Ok(Acted::waits(rows, frame, batch));
    }
    Ok(Acted::Done {
        batch,
        emitted: rows.n as u16,
        result: rows.result,
    })
}

/// The row phase 1 stops at for an open choice ([`replace::early_turn`]), if one waits.
#[inline(always)]
fn early_turn<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &Rows<'_>,
) -> Result<Option<usize>, ReplError>
where
    G::Derived: Buffer,
{
    if !rows.rows().iter().any(entering::chosen::pending) {
        return Ok(None);
    }
    replace::early_turn(g, d, pcx, rows)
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
    // question comes before phase 1 runs on the rows of its player. The
    // players before that one order theirs first (CR 101.4).
    let turn = if choosing && !gx_state::mutant::on("read-ahead-asked-after-replacements") {
        early_turn(g, d, pcx, rows)?
    } else {
        None
    };
    if turn == Some(0) {
        take_batch(g, batch)?;
        entering::late::staged_so(rows);
        let frame =
            control::replace::suspend_ahead::<J, L, G>(g, d, log, rows, (batch, 0), run.payload)
                .map_err(ActError::Frame)?;
        return Ok(Acted::waits(rows, frame, batch));
    }
    let chance_shuf = if pcx.prog.has_chance_rows() {
        run.shuf
    } else {
        None
    };
    let next = match turn.and_then(|at| replace::Stop::of(rows, at)) {
        None => replace::phase1_via(g, d, pcx, rows, 0, None, chance_shuf)?,
        Some(stop) => {
            let from = (0, None, chance_shuf);
            replace::phase1_to((&mut *g, &mut *d, &mut *pcx), rows, from, stop)?
        }
    };
    if let Phase1::Choose { cursor, .. } = next
        && replace::drawn::waits(rows, cursor)
    {
        return one_by_one::<J, L, G, O>(g, d, log, pcx, rows, (batch, cursor), run);
    }
    finish_at::<J, L, G, O>(g, d, log, pcx, rows, (batch, choosing, next), run)
}

/// Draws that took the place of one draw, the next of them, row `cut`, one that something may
/// replace: the rows before it are written as `batch`, then phase 1 looks at it and those after it
/// anew, as a batch of their own (CR 121.2). All or nothing.
#[cold]
#[inline(never)]
fn one_by_one<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (mut batch, mut cut): (u16, usize),
    run: Run<'_, O>,
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    let m = guard::<J, L, G>(g, log).map_err(|e| ActError::Batch(e.into()))?;
    let shuf = run.shuf.filter(|_| pcx.prog.has_chance_rows());
    let mut written = 0;
    let out = (|| loop {
        let again = Run {
            obs: &mut *run.obs,
            ..run
        };
        if let Some(frame) =
            commit::commit_first::<J, L, G, O>(g, d, log, pcx, rows, (batch, cut), again)?
        {
            return Ok(Acted::waits(rows, frame, batch));
        }
        written += cut as u16;
        batch = next_batch(g).map_err(ActError::Batch)?;
        let next = if replace::drawn::runs(rows.rows(), 0) {
            // CR 614.11: the rows before the routine are done, and it is next.
            gx_view::repl_index::refresh_only(g, d, &pcx.prog, &mut pcx.work)
                .map_err(ReplError::Derive)?;
            replace::drawn::stop(0)
        } else {
            replace::phase1_via(g, d, pcx, rows, 0, None, shuf)?
        };
        match next {
            Phase1::Choose { cursor, .. } if replace::drawn::waits(rows, cursor) => cut = cursor,
            _ => {
                let run = Run {
                    obs: &mut *run.obs,
                    ..run
                };
                let at = (batch, true, next);
                return finish_at::<J, L, G, O>(g, d, log, pcx, rows, at, run);
            }
        }
    })()
    .map(|acted| match acted {
        Acted::Done {
            batch,
            emitted,
            result,
        } => Acted::Done {
            batch,
            emitted: emitted + written,
            result,
        },
        waits @ Acted::Suspended { .. } => waits,
    });
    if out.is_err() {
        undo_guard::<J, L, G>(g, d, log, m).map_err(ActError::Batch)?;
        return out;
    }
    commit_guard::<J, L, G>(g, log, m).map_err(|e| ActError::Batch(EmitError::Mark(e)))?;
    out
}

/// The texts that follow damage, row `cut` and those behind it: the rows before them are written as
/// `batch`, then the first text runs in a frame that holds the rest (CR 615.5).
#[cold]
#[inline(never)]
fn after_damage<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (batch, cut): (u16, usize),
    run: Run<'_, O>,
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    replace::rider::unlink(rows);
    if cut != 0 {
        return one_by_one::<J, L, G, O>(g, d, log, pcx, rows, (batch, cut), run);
    }
    take_batch(g, batch)?;
    control::replace::suspend_run::<J, L, G>(g, d, log, rows, (batch, 0), run.payload)
}

/// [`one_by_one`] or [`after_damage`] on a batch resumed from a `Replace` frame. Observes nothing.
pub(crate) fn draw_on<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    at: (u16, usize),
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
    after_damage::<J, L, G, observe::NoObserve>(g, d, log, pcx, rows, at, run)
}

/// Whether a permanent of several cards goes into its owner's library in `rows` and that player has the order
/// to say (CR 731.3a), which marks its move. Costs a game without such a permanent one test.
#[inline(always)]
pub(crate) fn tucks<G: EmitStore + ?Sized>(g: &mut G, rows: &mut Rows<'_>) -> bool {
    let (_, (piles, free)) = g.regions_piles();
    gx_state::event::emit::pile::any(piles, free) && control::replace::tucked::stage(g, rows)
}

/// What follows phase 1, which stopped at `next`: a question's frame, or phases 2 to 4.
fn finish_at<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (batch, choosing, next): (u16, bool, Phase1),
    run: Run<'_, O>,
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    match next {
        Phase1::Choose {
            cursor,
            cand,
            own_cand,
            decider,
        } => {
            let open = control::replace::Open {
                batch,
                cursor,
                cand,
                own_cand,
                decider,
            };
            take_batch(g, batch)?;
            entering::late::staged_so(rows);
            if decider == replace::drawn::ROUTINE {
                let (at, payload) = ((batch, cursor), run.payload);
                return control::replace::suspend_run::<J, L, G>(g, d, log, rows, at, payload);
            }
            let frame = control::replace::suspend::<J, L, G>(g, d, log, rows, &open, run.payload)
                .map_err(ActError::Frame)?;
            Ok(Acted::waits(rows, frame, batch))
        }
        Phase1::Ahead { cursor } => {
            take_batch(g, batch)?;
            entering::late::staged_so(rows);
            let at = (batch, cursor + 1);
            let frame =
                control::replace::suspend_ahead::<J, L, G>(g, d, log, rows, at, run.payload)
                    .map_err(ActError::Frame)?;
            Ok(Acted::waits(rows, frame, batch))
        }
        Phase1::Done => {
            // CR 614.1c, 614.12, 614.17c, 607.2: "as this enters, choose ..."
            // is posed only for moves that survived phase 1 onto the
            // battlefield, and before phases 2 to 4 write the batch.
            // What a replacement effect makes attack asks whom (CR 508.4; `joins::arrive`).
            if tucks(g, rows)
                || (choosing
                    || rows.result & replace::result::MODIFIED != 0
                    || rows.rows().iter().any(entering::late::is_create))
                    && rows.rows().iter().any(entering::chosen::pending)
            {
                take_batch(g, batch)?;
                let frame =
                    control::replace::suspend_entry::<J, L, G>(g, d, log, rows, batch, run.payload)
                        .map_err(ActError::Frame)?;
                return Ok(Acted::waits(rows, frame, batch));
            }
            if let Some(cut) = replace::drawn::behind(rows) {
                return after_damage::<J, L, G, O>(g, d, log, pcx, rows, (batch, cut), run);
            }
            replace::rider::unlink(rows);
            let asked = commit_held::<J, L, G, O>(g, d, log, pcx, rows, batch, run)?;
            if pcx.prog.has_turn_entries() && entering::turn::after_flip() {
                entering::turn::emit_after::<J, L, G>(g, d, log, pcx, rows.rows())?;
            }
            if let Some(frame) = asked {
                return Ok(Acted::waits(rows, frame, batch));
            }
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
        let before = rows.get(..i).unwrap_or(&[]);
        let k = before
            .iter()
            .filter(|e| kind_of(e.kind) == Some(K::Draw) && e.seat() == seat)
            .count();
        row.a = draw_nth(g, seat, k, before);
    }
    row
}

/// The `k`-th card from the top of `seat`'s library now that no row of
/// `before` moves away first (a mill, or a commander sent to the command zone
/// instead of drawn, CR 903.9b), or 0 (empty).
fn draw_nth<G: EmitStore + ?Sized>(g: &mut G, seat: u8, k: usize, before: &[Event]) -> u32 {
    let r = g.regions();
    let lib = (zone::library(seat as usize), r.n);
    let lib = zone::cards(r.order, r.zones, r.index, r.slots, lib);
    let moved = |o: u32| {
        before
            .iter()
            .any(|e| kind_of(e.kind) == Some(K::ZoneMove) && e.a == o)
    };
    (0..)
        .map_while(|j| zone::drawn(lib.clone(), j))
        .filter_map(|slot| {
            r.slots.get(slot as usize).map(|s| {
                ObjRef {
                    slot,
                    incarnation: s.incarnation,
                }
                .to_u32()
            })
        })
        .filter(|&o| !moved(o))
        .nth(k)
        .unwrap_or(0)
}

/// The most results one damage row stages (CR 120.3): counters, a
/// deathtouch flag, lost loyalty on a creature planeswalker, lifelink's
/// life gain, and the per-turn record of the damaged object (`link::DAMAGE_PAIR`).
pub const MAX_RESULTS: usize = 6;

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
    let src_slot = lki::here(g, None, src);
    let src_ch = {
        let live = src_slot.and_then(|x| chars::get(&d.view(), x));
        // A source that has left reads its last known information (CR
        // 608.2h, 113.7a, 400.7): the LKI row the resolving stack object holds,
        // an event-group member's, or a departed target's.
        live.or_else(|| (src != 0).then(|| held_lki(g, None, src)).flatten())
    };
    let (kw, src_ctl) = src_ch.map_or((0, None), |e| (chars::keywords(&e), Some(e.controller())));
    let kw = points::read_keywords(g, src_slot, kw);
    if to < SEAT_LIMIT {
        return toxic::seat_results(g, d, pcx, ev, src_ch.as_ref(), kw, out);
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
    // 702.26b): it is dealt nothing.
    let gone = |s: &Slot| s.zone != bf || s.status & zone::status::PHASED_OUT != 0;
    if g.regions().slots.get(si).is_none_or(gone) {
        return Ok(0);
    }
    let t = chars::get(&d.view(), si).map_or(0, |e| chars::types(&e));
    let life = (kw & chars::kw::LIFELINK != 0)
        .then_some(src_ctl)
        .flatten()
        .map(|c| {
            let tough = || chars::get(&d.view(), si).map_or(0, |e| e.toughness);
            Event::gain_life(ev.batch, c, points::lifelink_gain(n, tough), src)
        });
    let mut k = 0;
    let mut put = |e: Event| {
        if let Some(o) = out.get_mut(k) {
            *o = e;
            k += 1;
        }
    };
    // Engine point (CR 120.3e): damage from any source is dealt as -1/-1 counters.
    let minus = kw & points::minus_bits() != 0
        || (t & ty::CREATURE != 0 && gx_state::mutant::on("damage-dealt-as-counters"));
    if t & ty::CREATURE != 0 && minus {
        let c = u32::from(counter::MINUS_ONE) | points::minus_counters(kw, n).min(0xFFFF) << 8;
        put(points::minus_row(ev.batch, (to, src), src_ctl, c));
        if let Some(e) = points::wither_mark(kw, ev) {
            put(e);
        }
        // Deathtouch still counts when the damage is dealt as counters (CR
        // 702.2b, 704.5h): a zero-damage mark that only flags it.
        if kw & chars::kw::DEATHTOUCH != 0 {
            put(Event::new(K::MarkDamage, ev.batch)
                .with_a(to)
                .with_b(src)
                .with_flags(1));
        }
    } else if t == 0
        || t & ty::CREATURE != 0
        // Engine point (CR 120.1a): any permanent is dealt damage.
        || gx_state::mutant::on("damage-marks-any-permanent")
    {
        let dt = u8::from(points::deathtouch_mark(kw));
        put(Event::new(K::MarkDamage, ev.batch)
            .with_a(to)
            .with_b(src)
            .with_c(n)
            .with_flags(dt));
        if let Some(e) = points::destroyed_at_once(g, t, ev) {
            put(e);
        }
    }
    // Engine point (CR 120.3h): damage to a battle marks damage and leaves its
    // defense counters.
    if t & (ty::PLANESWALKER | BATTLE) != 0
        && !(t & BATTLE != 0 && gx_state::mutant::on("battle-damage-keeps-defense"))
    {
        let n = battle_loss(t, n);
        let c = u32::from(counter::LOYALTY + u8::from(t & BATTLE != 0)) | n.min(0xFFFF) << 8;
        put(damage_removal(ev.batch, to, src, c));
    }
    push_damage_extras(g, pcx.prog, ev, src_slot, (bf, t, life), put);
    Ok(k)
}

/// Pushes post-damage side effects (lifelink life gain and per-turn
/// `DAMAGE_PAIR` row for a live permanent or stack source; CR 120.3, 120.8).
fn push_damage_extras<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    ev: &Event,
    src_slot: Option<usize>,
    (bf, t, life): (u8, u16, Option<Event>),
    mut put: impl FnMut(Event),
) {
    // A permanent that cannot be dealt damage is dealt none (CR 120.1a):
    // no result, so no lifelink gain and no `DamageDealt` (120.8; F5).
    if t != 0 && t & (ty::CREATURE | BATTLE | ty::PLANESWALKER) == 0 {
        return;
    }
    if let Some(e) = life {
        put(e);
    }
    if !prog.has_damage_pairs() || gx_state::mutant::on("damage-pair-never-written") {
        return;
    }
    // A spell on the stack is one object for its whole resolution (CR 400.7): the
    // creatures it hurt are those "dealt damage this way" (CR 608.2c).
    let stack = zone::stack(g.regions().n);
    if src_slot.is_some_and(|s| {
        g.regions()
            .slots
            .get(s)
            .is_some_and(|sl| sl.zone == bf || sl.zone == stack)
    }) {
        put(Event::new(K::LinkSet, ev.batch)
            .with_a(ev.a)
            .with_b(
                u32::from(crate::marks::link::DAMAGE_PAIR)
                    | u32::from(crate::trigger::link::tag(ev.b)) << 16,
            )
            .with_cause(gx_state::event::emit::LINK_BY_VALUE));
    }
}

/// The counters damage `n` removes from a permanent of types `t` (CR 306.8,
/// 310.6). Engine points `battle-damage-removes-one` and
/// `planeswalker-damage-removes-one` (wrong, CR 120.3c): a battle loses one
/// defense counter, or a planeswalker one loyalty counter, whatever the
/// damage. Debug builds only.
#[inline(always)]
fn battle_loss(t: u16, n: u32) -> u32 {
    let one = if t & BATTLE != 0 {
        gx_state::mutant::on("battle-damage-removes-one")
    } else {
        gx_state::mutant::on("planeswalker-damage-removes-one")
    };
    if one { n.min(1) } else { n }
}

/// The removal of counters `c` from `to` that damage from `src` causes (CR
/// 120.3c, 120.3h, 122.6): the source rides in `b`; no player removes them.
#[inline(always)]
fn damage_removal(batch: u16, to: u32, src: u32, c: u32) -> Event {
    Event::new(K::RemoveCounters, batch)
        .with_a(to)
        .with_b(src)
        .with_c(c)
}
