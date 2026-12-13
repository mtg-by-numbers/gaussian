//! `chars::layer6_trace`: the layer-6 steps of the real walk, read without
//! committing (CR 613.1f, 613.6, 613.8a).
//!
//! A reader of a granted valued keyword (ward, toxic) needs the characteristics
//! the walk holds when each layer-6 entry applies, not the entry the walk ends
//! with: a layer-7c pump must not change who a power-filtered grant reached
//! (#1577), a started multi-part effect applies to the member set it fixed in
//! its first layer (613.6), and a dependency applies before the effect that
//! depends on it whatever the timestamps (613.8a, [`super::dep`]). So instead
//! of replaying the layer-6 entries, [`layer6_trace`] runs the same from-zero
//! walk a refresh runs (CR 613.4) over the caller's scratch and reports every
//! entry it applies. Nothing is committed: the `chars` bytes, the dirty bits
//! and the view generations are untouched, so the caller's view stays current.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::ce::part::Op;
use crate::derive::{self, Buffer, DeriveError, Program, Refresh, Source, Work};

/// One layer-6 entry the walk applied.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct L6Step {
    /// What it does ([`Op::AddKeywords`], [`Op::RemoveKeywords`],
    /// [`Op::RemoveAll`], or any other layer-6 part the trace passes through).
    pub op: Op,
    /// Its `arg`: the keyword bits and the valued code
    /// ([`super::WARD_ARG`], [`super::TOXIC_ARG`]).
    pub arg: u64,
    /// Whether `target` was in the member set the walk fixed for this entry.
    pub reaches: bool,
    /// The timestamp of the effect that made it (CR 613.7): one per effect,
    /// and not reused by another.
    pub ts: u32,
}

impl L6Step {
    /// The step of part `p` of the entry made at timestamp `ts`.
    pub(super) fn new(p: &crate::ce::part::Part, reaches: bool, ts: u32) -> Self {
        Self {
            op: p.op,
            arg: p.arg,
            reaches,
            ts,
        }
    }
}

/// The layer-6 steps of a from-zero `chars` walk, in the order the walk
/// applies them (CR 613.6, 613.7, 613.8a), as the object `target` sees them.
///
/// `chars` is pulled first, so the walk reads current `ce`. The walk then
/// restarts from zero over the caller's work buffers; it commits nothing
/// (no `chars` byte, no dirty bit, no generation), so it is safe on a current
/// view. A walk that cannot be built (an unbuilt layer) is the pull's
/// [`DeriveError`]; the visit runs only after the pull succeeds.
pub fn layer6_trace<G, D, P, W>(
    g: &G,
    d: &mut D,
    p: &P,
    w: &mut W,
    target: usize,
    visit: &mut dyn FnMut(L6Step),
) -> Result<(), DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    super::pull(g, d, p, w)?;
    let facts = g.facts();
    let mut parts = d.parts();
    let prog: &dyn Program = p;
    let mut work = w.walk_parts();
    let mut r = Refresh {
        facts: &facts,
        parts: &mut parts,
        prog,
        work: &mut work,
        full: true,
        take_seat: 0,
        take_slot: 0,
    };
    super::trace_walk(&mut r, target, visit)
}

/// Whether `chars` and `ce` hold a layer-6 entry the walk would report: with
/// none a trace returns immediately, so a caller can skip the walk.
#[inline]
pub fn has_layer6(v: &derive::View<'_>) -> bool {
    crate::ce::entries(v).any(|e| e.layer == crate::ce::part::layer::L6)
}
