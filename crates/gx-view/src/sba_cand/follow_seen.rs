//! The control sync's stamp (06 "Control follow"; CR 613.1b, 108.4, 110.2;
//! #483).
//!
//! `follow::sync` walks the battlefield segment while a layer-2 control entry
//! is live, and the walk finds a permanent only when its `chars` controller
//! differs from its store controller. Both sides change only with a
//! generation that only goes up (D11): `chars`' output generation
//! ([`derive::CHARS_OUT`], bumped when a refresh changes a field of some
//! entry) and the store `CONTROLLER` facet's ([`facet::CONTROLLER`]; a
//! `ControlChange`, a zone move and a rollback bump it). So after a pass that
//! gathered nothing, the wrapping sum of the two describes a state where the
//! next pass has nothing to do; equal at the next call, after the `chars`
//! pull, means nothing to do again, and the walk is skipped.
//!
//! The stamp is the last 4 bytes of the `sba_cand` region, after the legend
//! groups (09's part table). It is a cache, not a view: a zeroed `derived`
//! reads 0 and the sync walks (a stale stamp is never trusted).

use super::Layout;
use crate::derive::{self, Buffer};
use gx_state::event::facet;

/// The stamp the last pass that found nothing stored; 0 for a zeroed or
/// absent region.
pub fn get<D: Buffer + ?Sized>(d: &D) -> u32 {
    let v = d.view();
    let Some(l) = Layout::of(v.sba_cand.len()) else {
        return 0;
    };
    v.sba_cand
        .get(l.follow_seen()..l.follow_seen() + 4)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .map_or(0, u32::from_le_bytes)
}

/// Stores stamp `v` for the next pass.
pub fn set<D: Buffer + ?Sized>(d: &mut D, v: u32) {
    let len = d.view().sba_cand.len();
    let Some(l) = Layout::of(len) else {
        return;
    };
    if let Some(b) = d
        .parts()
        .sba_cand
        .get_mut(l.follow_seen()..l.follow_seen() + 4)
    {
        b.copy_from_slice(&v.to_le_bytes());
    }
}

/// The stamp now, from `derived`'s generations: `CHARS_OUT + gen(CONTROLLER)`,
/// never 0 (a sum of 0 reads as 1).
pub fn now<D: Buffer + ?Sized>(d: &D) -> u32 {
    let v = d.view();
    let at = 4 * facet::CONTROLLER.trailing_zeros() as usize;
    let mut w = [0u8; 4];
    if let Some(b) = v.generations.get(at..at + 4) {
        w.copy_from_slice(b);
    }
    u32::from_le_bytes(w)
        .wrapping_add(v.view_generation(derive::CHARS_OUT))
        .max(1)
}
