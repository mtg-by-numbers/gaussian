//! Whether a control effect that can end reaches a permanent (CR 613.1b,
//! 611.2a, 611.2c).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) "Control follow".
//!
//! The `GET #CONTROL_ENDS` read of `OwnersGainControl`: an effect that gives
//! each player what they own must also cover a permanent its owner holds only
//! because an ending effect says so, since that effect's end hands the
//! permanent back to an earlier holder. An entry counts when its part is
//! layer-2 control, it can reach the slot ([`delta::reaches`]: a conservative
//! read for a static with a filter), and it is a static (its source may leave)
//! or a record whose duration is not indefinite.

use gx_state::event::emit::dur;

use super::part::{Op, Program};
use super::{NO_RECORD, delta, entries, layer, part_of};
use crate::derive::{Facts, View};

/// Whether some live layer-2 control entry with an end can reach `slot`,
/// from a current `ce` (pull first).
pub fn control_ends_on(f: &Facts<'_>, v: &View<'_>, prog: &dyn Program, slot: usize) -> bool {
    entries(v).any(|e| {
        if e.layer != layer::L2 {
            return false;
        }
        let ends = e.record == NO_RECORD
            || f.ce
                .get(usize::from(e.record))
                .is_some_and(|r| r.dur_kind != dur::INDEFINITE);
        ends && part_of(prog, e.routine, e.part).map(|p| p.op) == Some(Op::Control)
            && delta::reaches(f, prog, &e, slot)
    })
}
