//! `gx-view::chars::scope::locked`: the wrong engines that fix a continuous
//! effect to the objects that were there before it (CR 611.2c, 611.3b).
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md); module map row
//! in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{CeEntry, ChEntry, Cx, NO_RECORD, Part, ch_flag};
use crate::ce::part::Op;

impl Cx<'_, '_> {
    /// Engine points (debug builds only), both wrong: `live-effect-locked`
    /// (CR 611.2c) locks a live effect as it is made, and
    /// `static-locked-at-entry` (CR 611.3b) fixes a static ability's effect
    /// to the objects on the battlefield before its source; an object that
    /// came later is outside it.
    #[inline]
    pub(super) fn locked_out(&self, e: &CeEntry, o: usize) -> bool {
        let wrong = if e.record != NO_RECORD {
            gx_state::mutant::on("live-effect-locked")
        } else {
            gx_state::mutant::on("static-locked-at-entry")
        };
        wrong && self.f.slots.get(o).is_some_and(|x| x.timestamp > e.ts)
    }

    /// Dynamic seat and object-exclusion tests on a live rules-only record
    /// (`RULE_LIVE_SEAT` in `CeRecord.regs[2]`, `RULE_LIVE_EXCLUDE` in
    /// `CeRecord.regs[0..2]`; CR 611.2c, 115.1, 400.7, 608.2d).
    #[inline]
    pub(super) fn live_rule_ok(&self, e: &CeEntry, p: &Part, entry: &ChEntry, o: usize) -> bool {
        if e.record == NO_RECORD || p.op != Op::Rule {
            return true;
        }
        let bits = p.arg as u16;
        let seat = bits & ch_flag::RULE_LIVE_SEAT != 0;
        let excl = bits & ch_flag::RULE_LIVE_EXCLUDE != 0;
        if !seat && !excl {
            return true;
        }
        let Some(rec) = self.f.ce.get(e.record as usize) else {
            return false;
        };
        if seat && !gx_state::mutant::on("live-rule-ignores-seat") {
            let want = u8::try_from(rec.regs[2]).unwrap_or(u8::MAX);
            if entry.controller() != want {
                return false;
            }
        }
        if excl && !gx_state::mutant::on("live-rule-ignores-exclude") {
            let obj = u32::from(rec.regs[0] as u16) | (u32::from(rec.regs[1] as u16) << 16);
            if obj != 0 && self.f.resolve(obj) == Some(o) {
                return false;
            }
        }
        true
    }
}
