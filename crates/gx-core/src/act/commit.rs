//! `gx-core::act::commit`: phases 2 to 4 over the final rows, the combat check
//! and the all-or-nothing guard (D4).
//!
//! Design: [03-events-journal.md](../../../../docs/hld/03-events-journal.md)
//! ("Event batches"), [08-triggers.md](../../../../docs/hld/08-triggers.md)
//! (phases 2 and 4), [10-combat.md](../../../../docs/hld/10-combat.md)
//! ("Combat check"). Split out of `act.rs` (#2739); a pure move.

use gx_state::event::{
    EmitError, EmitStore, Event, EventKind as K, commit_guard, guard, next_batch, undo_guard,
};
use gx_state::journal::{FullLog, Journal};
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

use super::quiet::{blockers_fell, empty_batch, leave_combat, quiet};
use super::shuffle::Pay;
use super::{
    ActError, Run, combat_skip, delayed_source, gone_token, joins, lapse, left_copy, left_types,
    listen, lki, observe, patch_hold, resolved, take_batch, tally, while_over,
};
use crate::control::replace::Waiting;
use crate::replace::{ReplError, Rows};
use crate::trigger::miracle;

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
///
/// Returns the question a card drawn by the batch asks (CR 702.94a), pushed after the batch under
/// one guard with it: whoever proposed the batch waits as for a replacement choice.
pub(super) fn commit<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    run: Run<'_, O>,
) -> Result<Option<u16>, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    let rare = pcx.prog.rare();
    let asks = rare & gx_prog::rare::MIRACLE != 0 && miracle::draws(rows);
    if asks || step_begun(g, rows).is_some() {
        let mut held = crate::replace::take_rows(&mut pcx.work)?;
        let staged = rows.iter().try_for_each(|&ev| held.push(ev));
        let out = match staged {
            Ok(()) => commit_held::<J, L, G, O>(g, d, log, pcx, &mut held, batch, run),
            Err(e) => Err(e.into()),
        };
        pcx.work.put_repl(held.into_buf());
        return out;
    }
    commit_now::<J, L, G, O>(g, d, log, pcx, rows, batch, (run, rare))?;
    Ok(None)
}

/// [`commit`] of the batch phase 1 staged in `rows`.
pub(super) fn commit_held<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    batch: u16,
    run: Run<'_, O>,
) -> Result<Option<u16>, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    if let Some(code) = step_begun(g, rows.rows()) {
        end_until(g, rows, code)?;
    }
    let rare = pcx.prog.rare();
    if rare & gx_prog::rare::MIRACLE != 0 && miracle::draws(rows.rows()) {
        return commit_asking::<J, L, G, O>(g, d, log, pcx, rows, batch, (run, rare));
    }
    commit_now::<J, L, G, O>(g, d, log, pcx, rows.rows(), batch, (run, rare))?;
    Ok(None)
}

/// The code of the step the batch `rows` begins, while some effect that ends at a named point is live.
#[inline]
fn step_begun<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> Option<u32> {
    let ev = rows.first().filter(|ev| ev.kind == K::StepBegin as u8)?;
    (g.regions().header.ce_clock != 0).then(|| ev.c())
}

/// The effects that last until step `code` end in the batch that begins it, so an ability "at the
/// beginning of" that step which one of them gave does not trigger, and one it took away does (CR 500.4,
/// 500.6). Phase 1 is done, so a step that is skipped ends none (614.10a). Those past the batch's room end
/// right after it (`control::step`).
#[cold]
#[inline(never)]
fn end_until<G: EmitStore + Source>(
    g: &mut G,
    rows: &mut Rows<'_>,
    code: u32,
) -> Result<(), ActError> {
    // Engine point: wrong, the step's triggers are matched first.
    if gx_state::mutant::on("until-step-ends-after-its-triggers") {
        return Ok(());
    }
    let room = rows.ev.len().min(rows.applied.len()).saturating_sub(rows.n);
    for k in gx_view::ce::until_step(&*g, code).take(room) {
        rows.push(Event::new(K::CeEnd, 0).with_c(u32::from(k)))?;
    }
    Ok(())
}

/// [`commit`] of draws while some card has miracle or a rule that shows the first card a player draws: the batch,
/// what is shown, then the question a card it drew asks.
/// Where the asked player draws again in the same batch (a draw replaced by several), the rows from
/// that draw on wait under the question, phase 1 done, and are written after the answer (CR 121.2):
/// a `Replace` frame at its entry stage with nothing left to ask, and a batch of their own.
#[cold]
#[inline(never)]
fn commit_asking<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    batch: u16,
    how: (Run<'_, O>, u32),
) -> Result<Option<u16>, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let first = miracle::Asks::of(g, &d.view(), pcx.prog, rows.rows(), batch);
    let Some((asks, cut)) = first else {
        return commit_now::<J, L, G, O>(g, d, log, pcx, rows.rows(), batch, how).map(|()| None);
    };
    let payload = how.0.payload;
    let m = guard::<J, L, G>(g, log).map_err(|e| ActError::Batch(e.into()))?;
    let now = rows.rows().get(..cut).unwrap_or(&[]);
    let waits = cut < rows.n;
    let asked = commit_now::<J, L, G, O>(g, d, log, pcx, now, batch, how)
        .and_then(|()| show::<J, L, G>(g, d, log, pcx, &asks))
        .and_then(|()| wait::<J, L, G>(g, d, log, rows, cut, payload))
        .and_then(|()| asks.pose::<J, L, G>(g, d, log, pcx))
        // A card that was given no miracle asks nothing: the rows that wait go on in their frame.
        .map(|top| top.or_else(|| waits.then(|| g.regions().control.top)));
    if asked.is_err() {
        undo_guard::<J, L, G>(g, d, log, m).map_err(ActError::Batch)?;
        return asked;
    }
    commit_guard::<J, L, G>(g, log, m).map_err(|e| ActError::Batch(EmitError::Mark(e)))?;
    asked
}

/// Writes the rows before `cut`, final ones, as `batch`, and leaves those from `cut` on in `rows`,
/// their replacements not looked at yet (CR 121.2). A card among the first that asks (CR 702.94a) has
/// them wait in a frame under the question this returns.
pub(super) fn commit_first<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (batch, cut): (u16, usize),
    run: Run<'_, O>,
) -> Result<Option<u16>, ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    let rare = pcx.prog.rare();
    let payload = run.payload;
    let first = rows.rows().get(..cut).unwrap_or(&[]);
    let asks = if rare & gx_prog::rare::MIRACLE != 0 && miracle::draws(first) {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        miracle::Asks::of(g, &d.view(), pcx.prog, first, batch)
    } else {
        None
    };
    let cut = asks.as_ref().map_or(cut, |a| a.1);
    let left = rows.applied.get(cut..rows.n).unwrap_or(&[]);
    let held = Waiting::of((&*g, &mut *d, &mut *pcx), left).map_err(ReplError::Derive)?;
    let now = rows.rows().get(..cut).unwrap_or(&[]);
    commit_now::<J, L, G, O>(g, d, log, pcx, now, batch, (run, rare))?;
    rows.drop_first(cut);
    if let Some(h) = held {
        let left = rows.applied.get_mut(..rows.n).unwrap_or(&mut []);
        h.renumber((&*g, &mut *d, &mut *pcx), left)
            .map_err(ReplError::Derive)?;
    }
    let Some((asks, _)) = asks else {
        return Ok(None);
    };
    show::<J, L, G>(g, d, log, pcx, &asks)?;
    if !asks.waits() {
        return Ok(None);
    }
    let batch = next_batch(g).map_err(ActError::Batch)?;
    // Its frame offers nothing, so phase 1 goes on in it with its first row.
    let open = crate::control::replace::Open {
        batch,
        cursor: 0,
        cand: gx_view::repl_index::EMPTY,
        own_cand: false,
        decider: 0,
    };
    crate::control::replace::suspend::<J, L, G>(g, d, log, rows, &open, payload)
        .map_err(ActError::Frame)?;
    let top = asks.pose::<J, L, G>(g, d, log, pcx)?;
    Ok(top.or_else(|| Some(g.regions().control.top)))
}

/// Reveals the cards that a rule has their players reveal as they draw them (CR 121.2, 701.20a), each once, with
/// an act for each permanent with such a rule where a trigger hears it.
fn show<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    asks: &miracle::Asks,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let rare = pcx.prog.rare();
    let all = (1u32 << g.regions().n) - 1;
    let mut write = |g: &mut G, d: &mut G::Derived, pcx: &mut PullCx<'_>, ev: Event| {
        let run = Run {
            payload: &[],
            obs: &mut observe::NoObserve,
            phase1: false,
            shuf: None,
        };
        let batch = next_batch(g).map_err(ActError::Batch)?;
        commit_now::<J, L, G, _>(g, d, log, pcx, &[ev], batch, (run, rare))
    };
    for seat in 0..g.regions().n as u8 {
        let Some(card) = asks.shown(g, seat) else {
            continue;
        };
        let ev = Event::new(K::Reveal, 0).with_a(card).with_b(all);
        write(g, d, pcx, ev)?;
        let mut by = None;
        while super::acts_on::heard(pcx.prog) {
            pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
            by = miracle::next(g, &d.view(), pcx.prog, (seat, false), by);
            let Some(by) = by else {
                break;
            };
            let kind = gx_state::event::emit::act_kind::REVEALS_DRAWN;
            write(g, d, pcx, super::acts_on::event(kind, seat, (by, card)))?;
        }
    }
    Ok(())
}

/// Puts the rows from `cut` on under the question that is posed next.
fn wait<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &mut Rows<'_>,
    cut: usize,
    payload: &[u16],
) -> Result<(), ActError> {
    if cut >= rows.n {
        return Ok(());
    }
    rows.drop_first(cut);
    let batch = next_batch(g).map_err(ActError::Batch)?;
    crate::control::replace::suspend_entry::<J, L, G>(g, d, log, rows, batch, payload)
        .map_err(ActError::Frame)?;
    Ok(())
}

/// [`commit`] without the question a drawn card can ask.
#[inline(always)]
fn commit_now<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    how: (Run<'_, O>, u32),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
    O: observe::Observe + ?Sized,
{
    commit_batch::<J, L, G, O>(g, d, log, pcx, rows, batch, how)?;
    lapse::end::<J, L, G>(g, d, log, pcx, rows)
}

/// [`commit_now`] without the "for as long as" effects the rows end ([`lapse`]).
#[inline(always)]
pub(super) fn commit_batch<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    (run, rare): (Run<'_, O>, u32),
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
    if tally::may_tally(rows) || tally::may_watch(pcx.prog, rows) {
        tally::with_scan(g, d, pcx, rows, |g, d, pcx, pre| {
            commit_rows::<J, L, G, O>(g, d, log, pcx, rows, batch, (run, combat, pre, rare))
        })?;
    } else {
        commit_rows::<J, L, G, O>(g, d, log, pcx, rows, batch, (run, combat, None, rare))?;
    }
    // CR 603.2: once the rows are heard. Costs one bit test while no row asks for a first time.
    if rare & (gx_prog::rare::FIRST_TAP | gx_prog::rare::FIRST_COUNTER) != 0 {
        crate::trigger::tapped::mark::<J, L, G>((g, d, log), (rows, batch), rare)
            .map_err(|err| ActError::Emit { row: 0, err })?;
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
    debug_assert!(
        !(0..rows.len()).any(|i| crate::replace::drawn::runs(rows, i))
            || crate::replace::drawn::written(),
        "a routine run in place of a draw is no event"
    );
    // CR 609.7a: before the snapshots, which read the store the rows find.
    if rare & (gx_prog::rare::SOURCE_PICK | gx_prog::rare::SOURCE_WHILE) != 0 {
        if rare & gx_prog::rare::SOURCE_PICK != 0 {
            gone_token::note::<J, L, G>((&mut *g, &mut *d, &mut *log), pcx, rows, batch)?;
        }
        // CR 611.2b: so are the durations the rows end before an effect begins.
        if rare & gx_prog::rare::SOURCE_WHILE != 0 && while_over::ends_one(rows) {
            while_over::note::<J, L, G>((&mut *g, &mut *d, &mut *log), pcx.prog, rows, batch)
                .map_err(|err| ActError::Emit { row: 0, err })?;
        }
    }
    // CR 106.12a, 113.7a: a permanent tapped for mana that its own cost takes is heard as it was.
    if rare & gx_prog::rare::ACTIVATED != 0 {
        crate::trigger::tapped::leaves::<J, L, G>((&mut *g, &mut *d, &mut *log), pcx, rows, batch)
            .map_err(ActError::Trigger)?;
    }
    // CR 608.2h: what one of two targets that share a creature type last had.
    if rare & gx_prog::rare::LEFT_TYPES != 0 {
        left_types::note::<J, L, G>((&mut *g, &mut *d, &mut *log), pcx, rows, batch)?;
    }
    // CR 603.10a, 607.5: whose copy a permanent was as it left.
    if rare & gx_prog::rare::LINKED != 0 {
        left_copy::note::<J, L, G>((&mut *g, &mut *d, &mut *log), rows, batch)?;
    }
    // CR 603.7d, 608.2h: a source that leaves while a delayed trigger waits is remembered.
    if rare & gx_prog::rare::DELAYED_SOURCE != 0 {
        delayed_source::note::<J, L, G>((&mut *g, &mut *d, &mut *log), pcx, rows, batch)?;
    }
    if lki::watching(g, rows, batch) {
        return lki::snapshots(g, d, pcx, rows, batch, |g, d, pcx, snaps| {
            commit_body::<J, L, G, O>(
                g,
                d,
                log,
                pcx,
                rows,
                batch,
                (run, combat, &snaps, pre, rare),
            )
        });
    }
    commit_body::<J, L, G, O>(
        g,
        d,
        log,
        pcx,
        rows,
        batch,
        (run, combat, &lki::Snaps::EMPTY, pre, rare),
    )
}

fn commit_body<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, O>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    (run, combat, snaps, pre, rare): (
        Run<'_, O>,
        u8,
        &lki::Snaps<'_>,
        Option<&tally::Pre<'_>>,
        u32,
    ),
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
    let (reflex, joins) = joins::marked(rows);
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
        && !(reflex || joins)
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
        let flags = (flags.0, flags.1, flags.2, flags.3, (room, taken, joins));
        let attacked = lki::any_heard(g, &*d, pcx.prog, rows, matches);
        let kept = lki::any_kept(g, &*d, pcx.prog, rows, matches);
        if attacked || kept || any_attached && !matches.as_slice().is_empty() {
            let prog = pcx.prog;
            let asked = (matches, kept);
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
    (pay, snaps, pre): (Pay<'_>, &lki::Snaps<'_>, Option<&tally::Pre<'_>>),
    (combat, inherent_dmg, speed_loss, siege_watch, (room, taken, joins)): (
        u8,
        bool,
        bool,
        Option<&crate::trigger::siege::SiegeWatch>,
        (bool, bool, bool),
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
            lki::emit_snaps::<J, L, G>(g, d, log, snaps, (rows, pcx.prog, batch))?;
        }
        // A ceased token's patch outlives its row for a batch that some trigger looks back at.
        let held = if matches.as_slice().is_empty() {
            None
        } else {
            patch_hold::hold::<J, L, G>((g, d, log), rows, batch)?
        };
        joins::write::<J, L, G>((g, d, log, pcx), rows, (batch, pay, pre), joins, matches)?;
        let tri = (|| -> Result<(), crate::trigger::TrigError> {
            if held.is_none() || !gx_state::mutant::on("ceased-token-trigger-lost") {
                crate::trigger::pend::<J, L, G>(g, d, log, (rows, left), batch, matches)?;
            }
            // Phase 4 with no pull when only the rows were written since
            // phase 2's pull and no refresh could hear them (`after_unheard`).
            let unheard = (snaps.is_empty() & !joins)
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
