//! `gx-core::verify`: full recompute and compare (feature).
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Built so far: the control stack's mark check ([`frames_below_mark`]).

use gx_state::event::emit::{RESOLVE_KIND, frame, set_tail};
use gx_state::store::d04_control_stack::FrameResolve;

/// The control-stack check of 04 "Writes to frames" (D6): under a `Cast`
/// or `Activate` mark, frame bytes below the marking frame do not change,
/// except the set-register words of a `Resolve` frame's set tail, which the
/// stale-slot sweep rewrites when a spell cast during resolution moves its
/// card (02 "Set registers", CR 400.7, 608.2g). `before` and `after` are
/// the frame bytes at the mark and now; `used` is the mark's `used`.
/// Returns the first changed byte that is not exempt.
pub fn frames_below_mark(before: &[u8], after: &[u8], used: usize) -> Result<(), usize> {
    let end = used.min(before.len()).min(after.len());
    let mut at = 0;
    while at < end {
        let size = before
            .get(at + frame::SIZE..at + frame::SIZE + 2)
            .and_then(|b| b.try_into().ok())
            .map_or(0, |b| usize::from(u16::from_le_bytes(b)));
        if size < frame::HEADER {
            // Not a frame: compare the rest byte for byte.
            return same(before, after, at, end);
        }
        let stop = (at + size).min(end);
        let kind = before.get(at + frame::KIND).copied();
        let swept = if kind == Some(RESOLVE_KIND) && size > FrameResolve::SIZE {
            at + FrameResolve::SIZE + set_tail::SETS
        } else {
            stop
        };
        same(before, after, at, swept.min(stop))?;
        at += size;
    }
    Ok(())
}

/// `before[from..upto] == after[from..upto]`, or the first offset that differs.
fn same(before: &[u8], after: &[u8], from: usize, upto: usize) -> Result<(), usize> {
    let (b, a) = (before.get(from..upto), after.get(from..upto));
    match (b, a) {
        (Some(b), Some(a)) => match b.iter().zip(a).position(|(x, y)| x != y) {
            Some(p) => Err(from + p),
            None => Ok(()),
        },
        _ => Err(from),
    }
}
