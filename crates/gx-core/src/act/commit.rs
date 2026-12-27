//! `gx-core::act::commit`: phases 2 to 4 over the final rows, the combat check
//! and the all-or-nothing guard (D4).
//!
//! Design: [03-events-journal.md](../../../../docs/hld/03-events-journal.md)
//! ("Event batches"), [08-triggers.md](../../../../docs/hld/08-triggers.md)
//! (phases 2 and 4), [10-combat.md](../../../../docs/hld/10-combat.md)
//! ("Combat check"). Split out of `act.rs` (#2739); a pure move.

use gx_state::event::{EmitError, EmitStore, Event, commit_guard, guard, undo_guard};
use gx_state::journal::{FullLog, Journal};
use gx_view::derive::{Buffer, PullCx, Source};

use super::quiet::{blockers_fell, emit_rows, empty_batch, leave_combat, quiet};
use super::shuffle::Pay;
use super::{
    ActError, Run, combat_skip, gone_token, listen, lki, observe, patch_hold, resolved, take_batch,
    tally,
};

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

/// What a batch asks of the combat table; 0 while no creature is in combat.
mod fight {
    /// The combat check runs (CR 506.4).
    pub(super) const CHECK: u8 = 1;
    /// A row puts a creature into a block no player declared (CR 509.4).
    pub(super) const ENTERED: u8 = 2;
}

/// [`commit_rows`] with the combat check (10 "Combat check", CR 506.4):
/// while the combatant table is not empty, a batch whose write-set meets
/// [`COMBAT_INPUTS`] pulls `chars` and emits a `RemoveFromCombat` per
/// combatant that left, in the same batch and under its guard, so a stall
/// rolls the whole batch back. Outside combat, or for a batch that changes
/// no type, control or attachment, it costs one compare; a batch of moves
/// outside play skips it too ([`combat_skip`], #394).
pub(super) fn commit<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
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
    let combat = if crate::control::combat::rows(&*g.regions().combat) != 0 {
        let check = rows.iter().any(|e| e.may_write() & COMBAT_INPUTS != 0)
            && !combat_skip::cannot_touch_combat(g, pcx.prog, rows);
        let entered = crate::trigger::keyword::any_entered_blocking(rows);
        (fight::CHECK * u8::from(check)) | (fight::ENTERED * u8::from(entered))
    } else {
        0
    };
    let rare = pcx.prog.rare();
    if tally::may_tally(rows) {
        tally::with_scan(g, d, pcx, rows, |g, d, pcx, pre| {
            commit_rows::<J, L, G, O>(g, d, log, pcx, rows, batch, (run, combat, pre, rare))
        })?;
    } else {
        commit_rows::<J, L, G, O>(g, d, log, pcx, rows, batch, (run, combat, None, rare))?;
    }
    // CR 603.8: a state trigger hears the state after each batch, not only at
    // priority; a state true between two batches of one resolution counts.
    // Costs one bit test while the program has no state trigger.
    if !rows.is_empty()
        && rare & gx_prog::rare::STATE != 0
        && crate::trigger::state_live(&*d)
        && !gx_state::mutant::on("state-trigger-only-at-priority")
        // The wrong hold test of `StateRepends` is measured at priority alone.
        && !crate::trigger::program::repends()
    {
        crate::trigger::check_state::<J, L, G>(g, d, log, pcx).map_err(ActError::Trigger)?;
    }
    Ok(())
}

fn commit_rows<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    (run, combat, pre, rare): (Run<'_, O>, u8, Option<&tally::Pre<'_>>, u32),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    if rows.is_empty() {
        return empty_batch::<J, L, G>((g, d, log), batch);
    }
    // CR 609.7a: before the snapshots, which read the store the rows find.
    if rare & gx_prog::rare::SOURCE_PICK != 0 {
        gone_token::note::<J, L, G>((g, d, log), pcx, rows, batch)?;
    }
    if lki::watching(g, rows, batch) {
        return lki::snapshots(g, d, pcx, rows, batch, |g, d, pcx, snaps| {
            commit_body::<J, L, G, O>(g, d, log, pcx, rows, batch, (run, combat, snaps, pre, rare))
        });
    }
    commit_body::<J, L, G, O>(
        g,
        d,
        log,
        pcx,
        rows,
        batch,
        (run, combat, lki::Snaps::EMPTY, pre, rare),
    )
}

fn commit_body<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    (run, combat, snaps, pre, rare): (Run<'_, O>, u8, lki::Snaps<'_>, Option<&tally::Pre<'_>>, u32),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    let pay = Pay {
        words: run.payload,
        shuf: run.shuf,
    };
    obs_look_back(run.obs, g, rows, batch);
    let inherent_dmg = (run.phase1 || crate::trigger::inherent::ring_active(g))
        && crate::trigger::inherent::has_combat_damage(g, rows);
    let speed_loss = crate::trigger::inherent::has_speed_loss(g, rows);
    // One test of the rare-parts word; each rule asks its rows behind it.
    let rare_rows = rare & gx_prog::rare::ROWS != 0;
    let siege_rem = rare_rows && crate::trigger::siege::has_defense_removal(pcx.prog, rows);
    let room = rare_rows
        && (crate::trigger::room::any(pcx.prog, rows)
            || crate::trigger::door::any(g, pcx.prog, rows));
    let reflex = crate::trigger::repl_reflex::any(rows);
    // CR 106.12a: the source of a mana ability that leaves for its own mana, where that is heard.
    let tapped = rare_rows && crate::trigger::tapped::any(g, pcx.prog, rows, rare);
    let taken = rare_rows && crate::trigger::initiative::any_taken(pcx.prog, rows);
    let held = rare_rows
        && (crate::trigger::suspend::any(pcx.prog, rows)
            || crate::trigger::madness::any(pcx.prog, rows));
    // CR 715.2b: a Saga's lore rows are one per object per batch.
    if rare & gx_prog::rare::SAGA != 0 {
        crate::trigger::program::chapter::one_lore_row_each(rows).map_err(ActError::Trigger)?;
    }
    if combat == 0
        && !inherent_dmg
        && !speed_loss
        && !siege_rem
        && !room
        && !taken
        && !held
        && !reflex
        && !tapped
        && snaps.is_empty()
        && listen::unheard(&*g, &mut *d, pcx.prog, rows)
    {
        quiet::<J, L, G>((g, d, log, pcx), rows, batch, (pay, pre))?;
        obs_after_write(run.obs, rows, batch);
        return Ok(());
    }
    let siege_watch = if siege_rem {
        Some(crate::trigger::siege::watch_batch_cold(g, d, pcx, rows).map_err(ActError::Trigger)?)
    } else {
        None
    };
    let mut body = |matches: &mut crate::trigger::Matches<'_>| -> Result<(), ActError> {
        let any_attached = crate::trigger::look_back(g, d, pcx, rows, batch, matches)
            .map_err(ActError::Trigger)?;
        if tapped {
            crate::trigger::tapped::hear(g, &*d, pcx.prog, rows, matches)
                .map_err(ActError::Trigger)?;
        }
        let flags = (combat, inherent_dmg, speed_loss, siege_watch.as_ref());
        let flags = (flags.0, flags.1, flags.2, flags.3, (room, taken));
        let attacked = lki::any_heard(g, &*d, pcx.prog, rows, matches);
        let counters = lki::any_counted(g, &*d, pcx.prog, rows, matches);
        if attacked || counters || any_attached && !matches.as_slice().is_empty() {
            let prog = pcx.prog;
            let asked = (matches, counters);
            lki::with_left((g, d, prog), rows, asked, |g, d, matches, left| {
                commit_phases::<J, L, G>(
                    (g, d, log, pcx),
                    (rows, left, batch),
                    (pay, snaps, pre),
                    flags,
                    matches,
                )
            })?;
        } else {
            commit_phases::<J, L, G>(
                (g, d, log, pcx),
                (rows, lki::LeftRows::default(), batch),
                (pay, snaps, pre),
                flags,
                matches,
            )?;
        }
        Ok(())
    };
    with_lists(rows.len(), &mut body)?;
    obs_after_write(run.obs, rows, batch);
    Ok(())
}

#[inline(always)]
fn obs_look_back<G: EmitStore + Source, O: observe::Observe + ?Sized>(
    obs: &mut O,
    g: &mut G,
    rows: &[Event],
    batch: u16,
) {
    if obs.enabled() {
        for i in 0..rows.len() {
            let ev = resolved(g, rows, i, batch);
            let lki = lki::lki_of(g, &ev);
            obs.look_back(&ev, lki.as_ref());
        }
    }
}

#[inline(always)]
fn obs_after_write<O: observe::Observe + ?Sized>(obs: &mut O, rows: &[Event], batch: u16) {
    if obs.enabled() {
        for ev in rows {
            obs.after_write(&Event { batch, ..*ev });
        }
    }
}

/// Runs `body` over the match list a batch of `rows` rows needs. A batch whose
/// matches outgrew the in-place list starts again over the larger one: from
/// before `look_back`, which emits nothing, and after `commit_phases` rolled
/// its guard back (a phase-4 overflow), so the second run sees the store and
/// log the first one did and every event is emitted once.
fn with_lists(
    rows: usize,
    body: &mut impl FnMut(&mut crate::trigger::Matches<'_>) -> Result<(), ActError>,
) -> Result<(), ActError> {
    match crate::trigger::with_matches(rows, &mut *body) {
        Err(ActError::Trigger(crate::trigger::TrigError::Matches(cap)))
            if (cap as usize) < crate::trigger::MAX_MATCHES =>
        {
            crate::trigger::with_spill(body)
        }
        r => r,
    }
}

/// Phases 3 and 4 under one undo guard: a refused row or phase-4 `TriggerPend`
/// rolls the batch back with it (W4-12; 03 "Savepoints").
fn commit_phases<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    (rows, left, batch): (&[Event], lki::LeftRows<'_>, u16),
    (pay, snaps, pre): (Pay<'_>, lki::Snaps<'_>, Option<&tally::Pre<'_>>),
    (combat, inherent_dmg, speed_loss, siege_watch, (room, taken)): (
        u8,
        bool,
        bool,
        Option<&crate::trigger::siege::SiegeWatch>,
        (bool, bool),
    ),
    matches: &mut crate::trigger::Matches,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let m = guard::<J, L, G>(g, log).map_err(|e| ActError::Batch(e.into()))?;
    let res = (|| -> Result<(), ActError> {
        // CR 509.3e: the blocker counts before the batch writes.
        let counts = if combat & fight::CHECK != 0 {
            crate::control::combat::count::Counts::take(g)
        } else {
            crate::control::combat::count::Counts::NONE
        };
        if !snaps.is_empty() {
            take_batch(g, batch)?;
            lki::emit_snaps::<J, L, G>(g, d, log, snaps, batch)?;
        }
        // A ceased token's patch outlives its row for the batch's triggers:
        // only a batch some trigger looks back at can need it. The ordinary
        // batch pays one test of `matches`.
        let held = if matches.as_slice().is_empty() {
            None
        } else {
            patch_hold::hold::<J, L, G>((g, d, log), rows, batch)?
        };
        emit_rows::<J, L, G>(g, d, log, pcx.prog, rows, batch, pay)?;
        if let Some(pre) = pre {
            tally::write::<J, L, G>((g, d, log, pcx), rows, batch, pre)?;
        }
        let tri = (|| -> Result<(), crate::trigger::TrigError> {
            if held.is_none() || !gx_state::mutant::on("ceased-token-trigger-lost") {
                crate::trigger::pend::<J, L, G>(g, d, log, (rows, left), batch, matches)?;
            }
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
                    (rows, left),
                    batch,
                    matches,
                )?;
            }
            if inherent_dmg {
                crate::trigger::inherent::combat_damage::<J, L, G>(
                    g, d, log, pcx.prog, rows, batch,
                )?;
            }
            if speed_loss {
                crate::trigger::inherent::pend_speed_up::<J, L, G>(g, d, log, batch)?;
            }
            crate::trigger::suspend::pend_last::<J, L, G>(g, d, log, pcx.prog, (rows, batch))?;
            if let Some(watch) = siege_watch.filter(|w| w.any()) {
                crate::trigger::siege::pend_defeated::<J, L, G>((g, d, log), pcx, watch, batch)?;
            }
            crate::trigger::madness::pend_exiled::<J, L, G>(g, d, log, pcx.prog, (rows, batch))?;
            crate::trigger::repl_reflex::pend::<J, L, G>(g, d, log, (rows, batch))?;
            if taken {
                crate::trigger::initiative::pend_taken::<J, L, G>(g, d, log, rows, batch)?;
            }
            if combat & fight::ENTERED != 0 {
                crate::trigger::keyword::pend_entered_blocking::<J, L, G>((g, d, log), pcx, rows)?;
            }
            if room {
                crate::trigger::room::pend_entered::<J, L, G>(g, d, log, pcx.prog, (rows, batch))?;
                crate::trigger::door::pend_opened::<J, L, G>(g, d, log, pcx, (rows, batch))?;
            }
            Ok(())
        })();
        tri.map_err(ActError::Trigger)?;
        if let Some(held) = &held {
            held.emit::<J, L, G>((g, d, log), batch, true)?;
        }
        if combat & fight::CHECK != 0 {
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
