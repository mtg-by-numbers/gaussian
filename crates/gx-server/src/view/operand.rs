//! `gx-server::view::operand`: wire formatting for `CHOOSE` options and their
//! shared object-operand base.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md);
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_core::control::{FrameKind, Topic, frame_at};
use gx_core::legal::operand::{self as legal_operand, Ref};
use gx_state::event::EmitStore;
use gx_state::store::d09_sba::SbaFrame;

use super::{For, ref_of};
use crate::json::Out;
use crate::session::St;

/// The `Sba` frame's open check byte (`crates/gx-core/src/control/sba.rs`
/// `CHOICE`).
const SBA_CHOICE: usize = offset_of!(SbaFrame, choice);

/// A `CHOOSE` option: its operand `n`, and for a target (topic `Target`,
/// CR 601.2c) the seat or object it names. `own` is the owner of the
/// object the option names, which every seat knows: a target's object
/// (`legal_operand::target`), or for a hand, permanent, or legend choice
/// (CR 701.9, 701.21, 704.5j) the slot `n - OBJECT_BASE`. An option that
/// names no object (a seat, an amount, a mode, an answer) has no `own`.
pub(super) fn choose(o: &mut Out, f: &mut For<'_>, n: u32, topic: Topic) {
    o.int("n", i64::from(n));
    let slot = match topic {
        Topic::Target => match legal_operand::target(n) {
            Ref::Object(slot) => Some(slot),
            Ref::Seat(_) => None,
        },
        Topic::Hand | Topic::Permanent | Topic::StateBased => object_base(f.g, topic)
            .and_then(|base| n.checked_sub(base))
            .and_then(|s| u16::try_from(s).ok()),
        _ => None,
    };
    if let Some(slot) = slot {
        let own = EmitStore::regions(f.g)
            .slots
            .get(usize::from(slot))
            .map_or(u8::MAX, |s| s.owner());
        o.int("own", i64::from(own));
    }
    if topic == Topic::Target {
        ref_of(o, f, "target", legal_operand::target(n));
    }
}

/// What the engine adds to a slot to make an object operand, delegated to
/// [`legal_operand::object_base`].
/// Cost: one frame header read (plus one choice byte on an `Sba` frame).
fn object_base(g: &mut St, topic: Topic) -> Option<u32> {
    let r = EmitStore::regions(g);
    let top = (r.control.depth != 0)
        .then(|| frame_at(r.frames, r.control.used, r.control.top))
        .flatten();
    top.and_then(|f| {
        let sba_choice = if f.kind == FrameKind::Sba {
            r.frames
                .get(usize::from(f.at) + SBA_CHOICE)
                .copied()
                .unwrap_or(0)
        } else {
            0
        };
        legal_operand::object_base(topic, f.kind, f.pc, sba_choice)
    })
}
