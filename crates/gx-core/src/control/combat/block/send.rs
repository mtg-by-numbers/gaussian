//! `gx-core::control::combat::block::send`: the declaration point of the
//! `DeclareBlockers` frame (CR 509.1, 509.3e, 509.3g).
//!
//! Once the last defending seat is done, every blocker is declared: the frame
//! stages one `Act` of cause [`act_kind::BLOCKERS_DECLARED`] per live
//! attacking row and proposes the rows as one batch, before the declare
//! blockers step gives priority (CR 509.2a). A trigger that waits for "every
//! blocker is declared" sees the whole declaration, never one pair of it.

use gx_state::event::emit::{act_kind, combat_flag, combat_role};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, GameStore, StepError};
use crate::control::FrameRef;
use crate::control::step::{propose, stage};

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
