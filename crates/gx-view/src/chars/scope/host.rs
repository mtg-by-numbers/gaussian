//! `gx-view::chars::scope::host`: the `HOST_MATCHES` static condition, "as
//! long as enchanted creature is red" (CR 611.3a, 303.4, 301.5), decided in
//! the layer walk.
//!
//! The host is read from its walk entry as the layers stand when the gated
//! entry is applied (CR 613.6). `gx-compile` serves the filter only for a
//! static whose parts all apply in layer 6 or later and only for a filter that
//! reads types, subtypes, colours or the controller, which are final by then,
//! so the test never reads a characteristic the gated static writes (CR
//! 613.1, 613.8: the loop `ControlsWhere` avoids the same way).
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Static
//! conditions").

use crate::chars::Walk;
use gx_state::store::d06_layers::CeEntry;

impl Walk<'_, '_> {
    /// Whether the `HOST_MATCHES` condition of entry `e`, whose effect is
    /// controlled by `ctl`, holds: the object its source is attached to still
    /// resolves (CR 400.7) and passes the static's filter against the walk as
    /// it stands. With no host, or a row that carries no filter, it never
    /// holds. `SOURCE_MATCHES` tests the source itself the same way, with its
    /// counters and status read as they stand (CR 122.1).
    #[cold]
    #[inline(never)]
    pub(super) fn host_matches(&self, e: &CeEntry, ctl: u8) -> bool {
        let src = e.src as u16 as usize;
        let Some(slot) = self.f.slots.get(src) else {
            return false;
        };
        // `SOURCE_MATCHES` (CR 611.3a, 122.1): the static's own source.
        let host = if e.reserve as u8 == crate::ce::part::static_cond::SOURCE_MATCHES {
            if gx_state::mutant::on("static-source-filter-ignored") {
                return true;
            }
            let (mask, _) = crate::ce::cond::entry_arg(self.f, self.prog, slot, e);
            if mask & crate::ce::part::static_cond::SOURCE_ALT_PAID != 0
                && self
                    .f
                    .slot_facts
                    .get(src)
                    .is_none_or(|&w| gx_state::facts::get(w, gx_state::facts::ALT) == 0)
            {
                return false;
            }
            src
        } else {
            let Some(host) = self.f.resolve(slot.attached) else {
                return false;
            };
            host
        };
        let Some(w) = self.entry(host) else {
            return false;
        };
        // Engine point: the host is not tested, any host passes.
        if gx_state::mutant::on("static-host-filter-ignored") {
            return true;
        }
        let Some(g) = crate::ce::cond::entry_filter(self.f, self.prog, slot, e) else {
            return false;
        };
        let cx = super::Cx {
            f: self.f,
            entries: self.entries(),
            prog: self.prog,
            words: self.words,
            stride: self.stride,
            chosen: &self.chosen_memo,
        };
        cx.program_filter(g, e, &w, ctl, host)
    }
}
