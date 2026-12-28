//! `gx-core::act::lapse`: a "for as long as" duration ends at once as its condition stops being true
//! (CR 611.2b), so the next instruction of the same resolution no longer sees the effect (CR 608.2c).
//!
//! The one place that ends them after an event: every batch `act` writes, in a resolution, a cost or a
//! turn-based action, is followed by [`end`]. After the batch and not inside it: the events of one batch
//! happen at the same time, so each of them still finds the effect, and only what comes next does not.
//! What one of them ends may end the next (a control effect that hangs on another), so it goes on until
//! nothing more ends; every round ends a live record, so there are no more rounds than records.
//!
//! Cost: one count in the store's header while nothing but clock durations is live (`ce_watch`), and one
//! pass over the live records while no "for as long as" one is. `chars` is pulled only for a duration
//! that reads a controller.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) "Durations".

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_view::ce::{self, Point};
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

use super::{ActError, Run, commit, observe};
use crate::control::step::{outlasts_phasing, waits_point};
use crate::replace::ReplError;

/// `CeEnd` rows of one batch; a longer list is finished by the next round.
const ENDS: usize = 32;

/// Ends each "for as long as" effect whose condition the batch `rows`, just written, made false.
#[inline]
pub(super) fn end<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if g.regions().header.ce_watch == 0 {
        return Ok(());
    }
    end_cold::<J, L, G>(g, d, log, pcx, rows)
}

#[cold]
#[inline(never)]
fn end_cold<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    // Engine points: wrong, it ends only as the next player would get priority, or, where that is a
    // permanent phasing out, after the untap (CR 702.26f, 502.3).
    if gx_state::mutant::on("while-ends-at-the-next-check")
        || gx_state::mutant::on("phasing-ends-effects-late")
            && rows.iter().any(|e| e.kind == K::PhaseOut as u8)
    {
        return Ok(());
    }
    // Every round but the last ends a live record.
    for _ in 0..=g.regions().ce.len() {
        let Some(chars) = ce::lapse_reads(&*g) else {
            return Ok(());
        };
        if chars {
            pcx.pull(&*g, &mut *d, ViewId::Chars)
                .map_err(|e| ActError::Replace(ReplError::Derive(e)))?;
        }
        let mut out = [0u16; ENDS];
        let prog = pcx.prog;
        let outlasts = |rec: &_| outlasts_phasing(prog, rec);
        let w = ce::watch(&*g, &d.view(), Point::Lapse, &outlasts, &mut out);
        let (mut ends, mut n) = ([Event::ZERO; ENDS], 0);
        for &k in out.iter().take(w.written) {
            if waits_point(g, k) {
                continue;
            }
            if let Some(e) = ends.get_mut(n) {
                *e = Event::new(K::CeEnd, 0).with_c(u32::from(k));
                n += 1;
            }
        }
        let ends = ends.get(..n).unwrap_or(&[]);
        if ends.is_empty() {
            return Ok(());
        }
        let batch = g.regions().header.batch_next;
        let run = Run {
            payload: &[],
            obs: &mut observe::NoObserve,
            phase1: false,
            shuf: None,
        };
        let rare = pcx.prog.rare();
        commit::commit_batch::<J, L, G, _>(g, d, log, pcx, ends, batch, (run, rare))?;
        // Engine point (CR 611.2b): wrong, the first round is the only one.
        if gx_state::mutant::on("phasing-ends-one-link") {
            return Ok(());
        }
    }
    Ok(())
}
