//! Buried `Replace` frames across a departure that itself suspends in a
//! `Replace` frame (CR 800.4a, 616.1, 614.5; docs/hld/13-multiplayer.md
//! "Leave", issue #374).
//!
//! When a departure batch suspends on a replacement choice of its own (such as
//! an 800.4a step-3 exile row) while another `Replace` frame `r` (or an
//! entry-choice `Choose` atop `Replace(ENTRY)`) is already open underneath it:
//! 1. [`translate_buried`] runs during `leave::withdraw` while `r` is buried:
//!    it never pops `r` from under the departure's frame, and translates `r`'s
//!    applied sets in-place via `FrameSet` for any replacement sources that
//!    ceased in earlier batches of the departure.
//! 2. [`before`] and [`after`] run when the top `Replace` frame commits and
//!    pops: [`before`] keys `r` right before the top frame commits, and
//!    [`after`] drains any remaining owed departure batches and rebuilds `r`
//!    once `r` is back on top.

use gx_state::event::emit::frame;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::repl_index::{self, Bits};

use super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError, replace_run};
use super::rebuild::{Keys, build_translation, entry_replace_frame, remap_set};
use super::{Frame, Off, RUN_SET};

/// A buried `Replace` frame keyed right before the `Replace` frame above it
/// commits.
pub(super) struct Buried {
    frame: FrameRef,
    pop_choose: bool,
    keys: Keys,
}

/// Checks whether a `Replace` frame (or an entry-choice `Choose` atop
/// `Replace(ENTRY)`) sits directly beneath `f`, and keys it before `f` commits.
/// One frame-header read when `f.below` is not `Replace` or `Choose`.
#[inline]
pub(super) fn before<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<Buried>, StepError> {
    if f.below == frame::NONE_BELOW {
        return Ok(None);
    }
    let Some(below) = cx.frame(f.below) else {
        return Ok(None);
    };
    if !matches!(below.kind, FrameKind::Replace | FrameKind::Choose) {
        return Ok(None);
    }
    before_slow(cx, below)
}

#[cold]
#[inline(never)]
fn before_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    below: FrameRef,
) -> Result<Option<Buried>, StepError> {
    let Some(r) = entry_replace_frame(cx, below) else {
        return Ok(None);
    };
    let keys = Keys::for_frame(cx, r)?;
    Ok(Some(Buried {
        frame: r,
        pop_choose: below.kind == FrameKind::Choose,
        keys,
    }))
}

/// Finishes a buried `Replace` frame after the frame above it popped and
/// committed: drains any still-owed departure batches first, then rebuilds the
/// resurfaced frame (or translates its applied sets again if another departure
/// batch suspended above it).
#[cold]
#[inline(never)]
pub(super) fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: Buried,
) -> Result<(), StepError> {
    if super::super::leave::owed(cx) && super::super::leave::rest(cx)? {
        return translate_buried(cx, b.frame, &b.keys);
    }
    if b.pop_choose && cx.top().is_some_and(|t| t.kind == FrameKind::Choose) {
        cx.pop()?;
    }
    if cx.top().is_some_and(|t| t.at == b.frame.at) {
        super::rebuilt(cx, b.frame, &b.keys)?;
    }
    Ok(())
}

/// Translates buried `Replace` frame `f`'s applied sets in-place via
/// `FrameSet` without popping `f` (CR 614.5, 800.4a): preserves applied-entry
/// identity across an earlier batch of a departure while another `Replace`
/// frame sits on top of `f`.
#[cold]
#[inline(never)]
pub(in crate::control) fn translate_buried<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    keys: &Keys,
) -> Result<(), StepError> {
    if f.pc == super::ENTRY || repl_index::is_empty(&keys.applied_union) {
        return Ok(());
    }
    let to = build_translation((&*cx.g, &mut *cx.d, &mut cx.env.derive), &keys.entries)
        .map_err(super::super::derive_error)?;
    let (o, runs, m, cursor_applied) = {
        let r = cx.g.regions();
        let o = Off::at(G::SLOTS);
        let frame = Frame::new(r.frames, f)?;
        let k = usize::from(frame.u16_at(o.count())?);
        let (runs, m, _) = super::decode::tail(&frame, &o, k)?;
        let applied = frame.set(o.applied(), o.sets)?;
        (o, runs, m, applied)
    };
    let remapped = remap_set(cursor_applied, &to);
    write_set(cx, usize::from(f.at) + o.applied(), &remapped, o.sets)?;
    for j in 0..m {
        let off = runs + j * replace_run(o.s) + RUN_SET;
        let run_set = {
            let r = cx.g.regions();
            let frame = Frame::new(r.frames, f)?;
            frame.set(off, o.sets)?
        };
        let remapped = remap_set(run_set, &to);
        write_set(cx, usize::from(f.at) + off, &remapped, o.sets)?;
    }
    Ok(())
}

/// Writes the first `nbytes` of `set` to frame byte offset `at` using
/// 8/4/2/1-byte `FrameSet` events.
fn write_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    set: &Bits,
    nbytes: usize,
) -> Result<(), StepError> {
    let mut bytes = [0u8; repl_index::SET_BYTES];
    repl_index::to_bytes(set, &mut bytes);
    let mut off = 0;
    while off + 8 <= nbytes {
        let w = u64::from_le_bytes(
            bytes
                .get(off..off + 8)
                .and_then(|s| s.try_into().ok())
                .unwrap_or([0; 8]),
        );
        cx.set(at + off, 8, w)?;
        off += 8;
    }
    if off + 4 <= nbytes {
        let w = u32::from_le_bytes(
            bytes
                .get(off..off + 4)
                .and_then(|s| s.try_into().ok())
                .unwrap_or([0; 4]),
        );
        cx.set(at + off, 4, u64::from(w))?;
        off += 4;
    }
    if off + 2 <= nbytes {
        let w = u16::from_le_bytes(
            bytes
                .get(off..off + 2)
                .and_then(|s| s.try_into().ok())
                .unwrap_or([0; 2]),
        );
        cx.set(at + off, 2, u64::from(w))?;
        off += 2;
    }
    if off < nbytes {
        let w = bytes.get(off).copied().unwrap_or(0);
        cx.set(at + off, 1, u64::from(w))?;
    }
    Ok(())
}
