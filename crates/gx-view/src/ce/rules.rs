//! Rules effects after the layer walk (CR 613.11).
//!
//! A stub: [`step`] changes nothing. The w11-rule brief fills it: it reads
//! `Program::has_rules` and the rule parts of the live statics once the
//! last layer has run, and records what they change for the engine to ask
//! (what may attack or block, 508.1, 509.1).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::derive::Refresh;

/// The rules step of a refresh: `words` and `rlist` are the walk's set and
/// its slot list, as `chars` computed them. Nothing for now.
pub fn step(r: &mut Refresh<'_, '_, '_>, words: usize, rlist: &[u16]) {
    let _ = (r, words, rlist);
}
