//! `gx-core::control::combat::block::send`: the declaration point of the
//! `DeclareBlockers` frame (CR 509.1, 509.1i, 509.2a, 509.3e, 509.3g).
//!
//! Once the last defending seat is done, every blocker is declared: the frame
//! observes every declared `DeclareBlocker` pair together in one closing batch
//! (CR 509.1i, 509.3, 702.25a), then stages one `Act` of cause
//! [`act_kind::BLOCKERS_DECLARED`] per live attacking row and proposes the
//! rows as one batch, before the declare blockers step gives priority
//! (CR 509.2a). Every block trigger sees the whole declaration after
//! characteristics are derived, never one mid-declaration pair.

use gx_state::event::emit::{act_kind, combat_flag, combat_role};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, GameStore, StepError};
use crate::control::FrameRef;
use crate::control::step::{propose, stage};
use crate::marks::done;
use gx_prog::side;

/// Every blocker is declared (CR 509.1): one `Act(BLOCKERS_DECLARED)` per
/// live attacking row, in row order, as one batch. `a` is the attacker's
/// `ObjRef`, `c` the number of live creatures blocking it (CR 509.3e), `seat`
/// the active seat, and flags bit 0 set when its row is marked blocked (CR
/// 509.1h: it was blocked, even if its blockers have all left, so 508.3f's
/// "isn't blocked" cannot fire for it). An attacker that entered attacking is
/// a live attacker too (CR 509.3g). No attacker row stages nothing, so a step
/// with no attackers emits nothing.
///
/// The frame's next pc is set first, so a batch suspended in a `Replace` frame
/// never re-stages when the frame resumes.
pub(super) fn declared<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    cx.set_pc(f.at, super::pc::POP)?;
    super::super::pull(cx)?;
    spread_bands(cx)?;
    if cx.env.derive.prog.side_flags() & side::flag(side::DONE_THIS_TURN) != 0 {
        remember(cx)?;
    }
    if !super::per_blocker_mutant() {
        observe_blockers(cx)?;
    }
    let seat = crate::control::step::active(cx.g);
    let mut k = 0;
    for i in 0..super::super::n_rows(cx.g) {
        let Some(c) = super::super::row(cx.g, i) else {
            continue;
        };
        if !super::super::is(cx.g, &c, combat_role::ATTACKER) {
            continue;
        }
        let blocked = c.flags & combat_flag::BLOCKED != 0;
        let n = super::super::damage::live_blockers(cx, i);
        let ev = Event::new(K::Act, 0)
            .with_a(c.obj)
            .with_c(n as u32)
            .with_seat(seat)
            .with_cause(act_kind::BLOCKERS_DECLARED)
            .with_flags(u8::from(blocked));
        // Engine point (CR 509.3c): "becomes blocked" once per blocker.
        let reps = if gx_state::mutant::on("blocked-fires-per-blocker") {
            n.max(1)
        } else {
            1
        };
        for _ in 0..reps {
            stage(cx, k, ev)?;
            k += 1;
        }
    }
    propose(cx, f.at, k)?;
    Ok(())
}

/// Notes on each creature declared as a blocker that it blocked this turn (CR 509.1g), for a program with a
/// filter that asks. The mark stays when it leaves combat or changes controller, and ends with the turn or the
/// object (CR 400.7). One put onto the battlefield blocking was never declared (CR 509.4).
#[cold]
#[inline(never)]
fn remember<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    for i in 0..super::super::n_rows(cx.g) {
        let Some(c) = super::super::row(cx.g, i) else {
            continue;
        };
        if !super::super::is(cx.g, &c, combat_role::BLOCKER) || c.flags & combat_flag::ENTERED != 0
        {
            continue;
        }
        let Some(ev) = done::add(cx.g, c.obj, done::BLOCKED) else {
            continue;
        };
        let batch = cx.batch()?;
        cx.emit_with(&Event { batch, ..ev }, &[])?;
    }
    Ok(())
}

/// CR 509.1i, 509.2a, 509.3, 702.25a: observes all declared `DeclareBlocker`
/// pairs together in one closing batch after every defending seat has declared
/// and characteristics are derived, then pends any flanking triggers.
fn observe_blockers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let mut k = 0usize;
    for p in 0..super::super::n_pairs(cx.g) {
        let Some(pr) = super::super::pair(cx.g, p) else {
            continue;
        };
        let Some(b) = super::super::row(cx.g, usize::from(pr.blocker)) else {
            continue;
        };
        if b.flags & combat_flag::ENTERED != 0 || !super::super::is(cx.g, &b, combat_role::BLOCKER)
        {
            continue;
        }
        let Some(a) = super::super::row(cx.g, usize::from(pr.attacker)) else {
            continue;
        };
        let ev = Event::new(K::DeclareBlocker, 0).with_a(b.obj).with_b(a.obj);
        stage(cx, k, ev)?;
        k += 1;
    }
    if k == 0 {
        return Ok(());
    }
    let env = &mut *cx.env;
    let rows = env.staged.get(..k).unwrap_or(&[]);
    crate::trigger::observe_batch::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows)
        .map_err(crate::trigger::step_error)?;
    for j in 0..k {
        let Some((blk, att)) = cx.env.staged.get(j).map(|e| (e.a, e.b)) else {
            continue;
        };
        super::pend_flanking_pair(cx, blk, att)?;
    }
    Ok(())
}

/// CR 702.22h: a creature declared as blocking one member of an attacking band
/// blocks every other member too, one `DeclareBlocker` pair each, in one batch
/// ahead of the closing observation (so every member "becomes blocked", 509.3c;
/// a bound such as menace was checked on the declared member only, 509.1b).
/// A pair a bandmate already has is not doubled (509.1a). The declared pairs
/// are read first, so the pairs this adds spread no further.
fn spread_bands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    // Engine point (CR 702.22h): a block on a band member blocks that member only.
    if gx_state::mutant::on("band-block-not-spread") {
        return Ok(());
    }
    let (rows, declared) = (super::super::n_rows(cx.g), super::super::n_pairs(cx.g));
    let mut batch = None;
    for p in 0..declared {
        let Some(pr) = super::super::pair(cx.g, p) else {
            continue;
        };
        let (Some(a), Some(b)) = (
            super::super::row(cx.g, usize::from(pr.attacker)),
            super::super::row(cx.g, usize::from(pr.blocker)),
        ) else {
            continue;
        };
        let band = a.bits_band & 0xF;
        if band == 0 || b.flags & combat_flag::ENTERED != 0 {
            continue;
        }
        for r in 0..rows {
            let Some(m) = super::super::row(cx.g, r) else {
                continue;
            };
            if r == usize::from(pr.attacker)
                || m.bits_band & 0xF != band
                || !super::super::is(cx.g, &m, combat_role::ATTACKER)
                || paired(cx.g, usize::from(pr.blocker), r)
            {
                continue;
            }
            let id = match batch {
                Some(id) => id,
                None => *batch.insert(cx.batch()?),
            };
            let ev = Event::new(K::DeclareBlocker, 0).with_a(b.obj).with_b(m.obj);
            cx.emit_with(&Event { batch: id, ..ev }, &[])?;
        }
    }
    Ok(())
}

/// Whether blocker row `b` already has a pair against attacker row `a`.
fn paired<G: EmitStore + ?Sized>(g: &mut G, b: usize, a: usize) -> bool {
    (0..super::super::n_pairs(g)).any(|p| {
        super::super::pair(g, p)
            .is_some_and(|x| usize::from(x.blocker) == b && usize::from(x.attacker) == a)
    })
}
