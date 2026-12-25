//! `gx-scenario::run::engine::reimport`: test support for the canonical blob
//! (docs/hld/12-state-blob.md): export the game canonically (the control
//! stack is set aside: canonical order refuses frames), import it back
//! and carry on, and re-stamp a game to a position that differs only in its
//! raw timestamps (CR 613.7). Handles follow their card, so they still
//! resolve after the slots move.

use super::{CoreEngine, Either, Game, Layout};
use gx_state::store::ObjRef;
use gx_state::zone;

/// Adds `by` to every raw timestamp of store `$g`, and to the timestamp bits
/// of a granted "activate only once" mark (CR 602.5c), which names one.
macro_rules! shift {
    ($g:expr, $by:expr) => {{
        let by: u32 = $by;
        for s in $g
            .slots
            .iter_mut()
            .filter(|s| s.timestamp != 0 && s.zone != gx_state::zone::NONE)
        {
            s.timestamp = s.timestamp.wrapping_add(by);
        }
        for r in $g.ce.iter_mut().filter(|r| r.ts != 0) {
            r.ts = r.ts.wrapping_add(by);
        }
        for c in $g.counter_spill.iter_mut().filter(|c| c.stamp != 0) {
            c.stamp = c.stamp.wrapping_add(by);
        }
        for r in $g.stickers.iter_mut().filter(|r| r.ts != 0) {
            r.ts = r.ts.wrapping_add(by);
        }
        for r in $g.links.iter_mut().filter(|r| {
            matches!(
                r.link,
                gx_core::marks::link::ACT_ONCE_GRANT | gx_core::marks::link::TRIG_ONCE_GRANT
            )
        }) {
            r.value = (r.value & 0xE000) | (r.value.wrapping_add(by as u16) & 0x1FFF);
        }
        $g.header.next_ts = $g.header.next_ts.wrapping_add(by);
    }};
}
pub(super) use shift;

/// The canonical bytes of `g`'s store, then the store replaced by importing
/// them and its views rebuilt; returns the bytes.
fn round_trip<G: Layout>(g: &mut Game<G>) -> Result<Vec<u8>, String> {
    let n = g.g.reimport(&mut g.whole)?;
    *g.d = *G::fresh_derived();
    // The slots moved: each handle's `ObjRef` is re-read from the slot of its card.
    let r = g.g.regions();
    for b in g.handles.values_mut() {
        let at = (0..r.slots.len()).find(|&i| !zone::bit(r.free, i) && r.slots[i].card == b.card);
        if let Some(i) = at {
            b.obj = ObjRef {
                slot: i as u16,
                incarnation: r.slots[i].incarnation,
            };
        }
    }
    Ok(g.whole[..n].to_vec())
}

impl CoreEngine {
    /// Exports the store in canonical order, imports it back over itself and
    /// rebuilds the views; the bytes exported. `None` before a setup.
    pub fn canon_round_trip(&mut self) -> Option<Result<Vec<u8>, String>> {
        each!(self, g => Some(round_trip(g)), None)
    }

    /// The canonical bytes of the store, the store unchanged.
    pub fn canon_export(&mut self) -> Option<Result<Vec<u8>, String>> {
        each!(self, g => Some(g.g.canon_bytes(&mut g.whole).map(|n| g.whole[..n].to_vec())), None)
    }

    /// Moves every raw timestamp up by `by`: the same position, other stamps.
    pub fn restamp(&mut self, by: u32) {
        each!(self, g => g.g.restamp(by), ())
    }
}
