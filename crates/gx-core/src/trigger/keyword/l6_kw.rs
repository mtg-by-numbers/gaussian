//! One object's keyword bits as layer 6 stands at a point in its walk
//! (CR 613.1f, 613.7, 613.7c): a filter read inside layer 6 sees the set the
//! walk holds there, never the entry the walk ends with.

use gx_state::event::counter::{KEYWORD_FROM, is_keyword};
use gx_state::store::d06_layers::{CeEntry, ChEntry};
use gx_state::store::{self, ObjRef};
use gx_view::ce;
use gx_view::ce::part::{Op, Part, layer};
use gx_view::chars::{self, kw};

use super::WardRead;

/// The 48 keyword bits of a signature (`chars::sig::KEYWORDS`).
const BITS: u64 = (1u64 << 48) - 1;

/// One object's keyword bits inside the layer-6 walk: the copiable face's,
/// plus every keyword counter and every layer-6 keyword effect the walk has
/// reached (CR 613.1f, 613.7c).
pub(crate) struct Keywords {
    bits: u64,
    /// The timestamp window the keyword counters have been applied through.
    from: u32,
}

impl Keywords {
    /// The set before layer 6: layer 1a has already set the copiable values
    /// the face names (CR 613.2a, 707.2).
    pub(crate) fn before(rd: &WardRead<'_>, e: &ChEntry) -> Self {
        Self {
            bits: chars::face_of_patched(rd.prog, rd.facts.patches, e.copy).keywords & BITS,
            from: 0,
        }
    }

    /// The set as it stands when `ce_e` applies. A CDA applies before the
    /// counters whatever its timestamp (CR 613.3), so it reads the set as it
    /// is; any other entry first takes every keyword counter older than its
    /// own timestamp (CR 613.7c).
    pub(crate) fn at(&mut self, rd: &WardRead<'_>, si: usize, ce_e: &CeEntry) -> u64 {
        if ce_e.flags & ce::flag::CDA != 0 {
            return self.bits;
        }
        self.bits |= counters(rd, si, self.from, ce_e.ts);
        self.from = self.from.max(ce_e.ts);
        self.bits
    }

    /// Applies layer-6 part `p` to the set (CR 613.1f): a grant, a loss, or
    /// every ability gone.
    pub(crate) fn apply(&mut self, p: &Part) {
        match p.op {
            Op::AddKeywords => self.bits |= p.arg & BITS,
            Op::RemoveKeywords => self.bits &= !lost(p.arg),
            Op::RemoveAll => self.bits = 0,
            _ => {}
        }
    }
}

/// The keyword bits a `RemoveKeywords` part with `arg` takes away (CR 702.11e:
/// losing hexproof loses every "hexproof from [quality]" too).
fn lost(arg: u64) -> u64 {
    let bits = arg & BITS;
    if bits & kw::HEXPROOF != 0 {
        bits | kw::HEXPROOF_FROM
    } else {
        bits
    }
}

/// Keyword counters on slot `si` stamped in `lo..hi`, as the keyword bits
/// they grant (CR 122.1b, 613.7c).
fn counters(rd: &WardRead<'_>, si: usize, lo: u32, hi: u32) -> u64 {
    let mut add = 0u64;
    let mut cell = rd.slots.get(si).map_or(0, |s| usize::from(s.spill));
    // A chain is at most the pool long; a longer walk is a corrupt chain.
    for _ in 0..rd.spill.len() {
        let Some(c) = rd.spill.get(cell) else { break };
        let id = (c.cell & 0xff) as u8;
        let within = (lo..hi).contains(&c.stamp) || (hi == u32::MAX && c.stamp == hi);
        if c.cell >> 8 != 0 && is_keyword(id) && within {
            add |= 1u64.checked_shl(u32::from(id - KEYWORD_FROM)).unwrap_or(0);
        }
        cell = usize::from(c.next);
    }
    add
}

/// Whether a filter of `ce_e` reads the keyword bits, so that the set they
/// stand in at `ce_e`'s point of the walk can change its answer (CR 613.1f).
pub(super) fn reads_keywords(rd: &WardRead<'_>, ce_e: &CeEntry) -> bool {
    rd.prog
        .part_filter(ce_e.routine, ce_e.part)
        .is_some_and(|f| f.chars_reads & gx_prog::op::spec::chars_field::CHARS_ABILITIES != 0)
}

/// Slot `si`'s keyword set as layer 6 stands just before `stop` (CR 613.1f,
/// 613.7): the entries before `stop` alone, replayed for this slot.
pub(super) fn before_entry(
    rd: &WardRead<'_>,
    stop: &CeEntry,
    si: usize,
    e: &ChEntry,
    dead: &[u16],
) -> u64 {
    let mut kws = Keywords::before(rd, e);
    for ce_e in ce::entries(rd.v) {
        if ce_e.layer != layer::L6 || ce_e.order >= stop.order {
            break;
        }
        let kw = kws.at(rd, si, &ce_e);
        let Some(p) = ce::entry_part(rd.prog, &ce_e) else {
            continue;
        };
        if !matches!(p.op, Op::AddKeywords | Op::RemoveKeywords | Op::RemoveAll) {
            continue;
        }
        if store::resolve(rd.slots, ObjRef::from_u32(ce_e.src)).is_some_and(|s| dead.contains(&s)) {
            continue;
        }
        if super::ce_reaches_slot(rd, &ce_e, &p, si, e, dead, kw) {
            kws.apply(&p);
        }
    }
    kws.bits
}
