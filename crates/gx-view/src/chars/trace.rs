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

use crate::ce;
use crate::ce::part::Op;
use crate::derive::{self, Buffer, DeriveError, Program, Refresh, Source, Work};
use gx_state::store::d06_layers::ChEntry;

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
    /// The object that made it (CR 113.10): the static's source, or the effect's.
    pub src: u32,
    /// For one of "all activated abilities of" a set of cards, the card it is of (CR 607.5); else 0.
    pub of: u32,
}

/// What a trace reads off the walk.
pub enum Visit<'a> {
    /// Each layer-6 entry applied, with whether it reaches the slot.
    Layer6(usize, &'a mut dyn FnMut(L6Step)),
    /// The slot's power and toughness after layer 7b (CR 208.4b).
    Base(usize, &'a mut Option<(i16, i16)>),
}

/// Writes the size slot `target` has now in the walk to `out`.
pub(super) fn note_base(walk: &[ChEntry], target: usize, out: &mut Option<(i16, i16)>) {
    *out = walk.get(target).map(|x| (x.power, x.toughness));
}

impl L6Step {
    /// The step of the ability `routine` that `op` gives, of the object `src`.
    pub(super) fn given(op: Op, routine: u16, reaches: bool, (src, ts): (u32, u32)) -> Self {
        Self {
            op,
            arg: u64::from(routine),
            reaches,
            ts,
            src,
            of: 0,
        }
    }

    /// The step of part `p` of the entry `src` made at timestamp `ts`.
    pub(super) fn new(p: &crate::ce::part::Part, reaches: bool, (src, ts): (u32, u32)) -> Self {
        Self {
            op: p.op,
            arg: p.arg,
            reaches,
            ts,
            src,
            of: 0,
        }
    }
}

/// Runs the walk a from-zero refresh runs over the work buffers without
/// committing: no `chars` byte, no dirty bit and no generation moves. The full
/// seed puts every slot below `derived`'s mark in R, so nothing the walk reads
/// is a committed entry of a slot the seed left alone. With `face_up`, that
/// slot is re-seeded without `status::FACE_DOWN` (CR 702.37e, 702.168d, 708.8).
#[cold]
#[inline(never)]
fn probe_walk<'a>(
    r: &'a mut Refresh<'_, '_, '_>,
    face_up: Option<usize>,
    visit: Option<Visit<'a>>,
) -> Result<(), DeriveError> {
    let hi = r.parts.dr.high();
    if hi == 0 {
        return Ok(());
    }
    let n_entries = ce::count_raw(r.parts.ce_orders);
    if let Some(n) = r.work.grants.first_mut() {
        *n = 0;
    }
    let words = r.parts.dr.s / 32;
    let r_words = words.min(hi.div_ceil(32));
    if let Some(set) = r.work.sets.get_mut(..r_words) {
        for (k, w) in set.iter_mut().enumerate() {
            let below = hi.saturating_sub(32 * k).min(32) as u32;
            *w = u32::MAX >> (32 - below);
        }
    }
    super::seed_walk(r, n_entries, r_words, hi);
    if let Some(si) = face_up
        && let Some(x) = r.work.walk.get_mut(si)
    {
        let sizes = super::base::sizes_live(r.facts, r.prog);
        super::base::write_base_face_up(r.facts, r.prog, si, sizes, x);
    }
    if n_entries != 0 {
        r.work.started.fill(0);
    }
    super::walk_layers(r, n_entries, words, r_words, &[], visit)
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
    probe_walk(&mut r, None, Some(Visit::Layer6(target, visit)))
}

/// The characteristics slot `target` would have if it were face up (CR 702.37e,
/// 702.168d, 708.8), after every continuous effect that would apply to it
/// across layers 1 through 7.
///
/// `chars` is pulled first, so the walk reads current `ce`. The walk then
/// restarts from zero over the caller's work buffers with `target` seeded
/// without `status::FACE_DOWN`; it commits nothing (no `chars` byte, no dirty
/// bit, no generation), so the caller's view stays current.
#[cold]
pub fn face_up<G, D, P, W>(
    g: &G,
    d: &mut D,
    p: &P,
    w: &mut W,
    target: usize,
) -> Result<Option<ChEntry>, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    super::pull(g, d, p, w)?;
    let facts = g.facts();
    let mut parts = d.parts();
    if target >= parts.dr.high() {
        return Ok(None);
    }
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
    probe_walk(&mut r, Some(target), None)?;
    Ok(r.work.walk.get(target).copied())
}

/// The base power and toughness of slot `target` (CR 208.4b): what it has after
/// the characteristic-defining abilities of layer 7a and the effects of layer 7b
/// that set it (CR 613.4a, 613.4b), before counters and every other change.
/// `None` for a slot past `derived`'s mark.
///
/// `chars` is pulled first. The walk restarts from zero over the caller's work
/// buffers and commits nothing, as [`layer6_trace`].
#[cold]
pub fn base_size<G, D, P, W>(
    g: &G,
    d: &mut D,
    p: &P,
    w: &mut W,
    target: usize,
) -> Result<Option<(i16, i16)>, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    super::pull(g, d, p, w)?;
    let facts = g.facts();
    let mut parts = d.parts();
    if target >= parts.dr.high() {
        return Ok(None);
    }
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
    let mut base = None;
    probe_walk(&mut r, None, Some(Visit::Base(target, &mut base)))?;
    Ok(base)
}

/// Whether `chars` and `ce` hold a layer-6 entry the walk would report: with
/// none a trace returns immediately, so a caller can skip the walk.
#[inline]
pub fn has_layer6(v: &derive::View<'_>) -> bool {
    crate::ce::entries(v).any(|e| e.layer == crate::ce::part::layer::L6)
}
