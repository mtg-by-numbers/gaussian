//! `gx-server::view::operand`: wire formatting for `CHOOSE` options and their
//! shared object-operand base.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md);
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_core::control::choose::{self as choose_frame, departed};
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

/// A `CHOOSE` option: for a convoke/improvise payment (`Topic::Mana`,
/// CR 702.51a, 702.126a), decodes `(slot, pip)` into the tapped permanent's
/// `"own"` seat, wire object reference `"src"`, and `"pip"` index without
/// emitting raw packed `"n"`. For other topics, emits operand `"n"`, `"own"`
/// for an object choice (targets, hand, permanent, or legend choices:
/// CR 601.2c, 701.9, 701.21, 704.5j), `"src"` (the object, its `"card"` only
/// where the seat may know it) for each of them but a target, `"card"` for a card that goes into a library next, and `"target"`
/// for `Topic::Target` and for what an entering object attacks or enchants. A source of damage that has ceased to exist (CR 609.7a) is
/// written as it last was, with `"gone":1`; its `"o"` is the slot of the ability on the
/// stack that refers to it. A library choice (CR 701.23a) names its slot likewise.
pub(super) fn choose(o: &mut Out, f: &mut For<'_>, n: u32, topic: Topic) {
    if topic == Topic::Mana {
        let (slot, pip) = gx_core::control::cast::convoke::decode(n);
        let own = EmitStore::regions(f.g)
            .slots
            .get(usize::from(slot))
            .map_or(u8::MAX, |s| s.owner());
        o.int("own", i64::from(own));
        ref_of(o, f, "src", Ref::Object(slot));
        o.int("pip", i64::from(pip));
        return;
    }
    let slot = offered(f.g, topic, n);
    let told = slot.map_or(0, |s| f.num(usize::from(s)) - i64::from(s));
    o.int("n", i64::from(n) + told);
    // CR 609.7a: a source of damage that has ceased to exist, by its last known information.
    let gone = slot.filter(|_| topic == Topic::Permanent);
    let gone = gone.and_then(|s| departed::shown(&f.g.regions_ref().into(), s).map(|d| (s, d)));
    if let Some((slot, d)) = gone {
        o.int("own", i64::from(d.owner));
        o.obj_at("src");
        o.int("o", f.num(usize::from(slot)));
        if d.card != 0 {
            o.int("card", i64::from(d.card));
            if d.face != 0 {
                o.int("face", i64::from(d.face));
            }
            f.defs.saw(d.card);
        }
        o.int("own", i64::from(d.owner));
        o.int("ctl", i64::from(d.controller));
        o.int("gone", 1);
        o.end_obj();
    } else if let Some(slot) = slot {
        let own = EmitStore::regions(f.g)
            .slots
            .get(usize::from(slot))
            .map_or(u8::MAX, |s| s.owner());
        o.int("own", i64::from(own));
        // The object the option picks, as any other option's `"src"`: its
        // `"card"` only where the seat may know it (CR 101.4a, 400.2).
        ref_of(o, f, "src", Ref::Object(slot));
    }
    match (topic, slot) {
        (Topic::Target, _) => ref_of(o, f, "target", legal_operand::target(n)),
        (Topic::Plain, Some(slot)) if ordering(f.g) => card_of(o, f, slot),
        (Topic::Plain, _) if placing(f.g) => ref_of(o, f, "target", legal_operand::target(n)),
        _ => {}
    }
}

/// The `"card"` in `slot`, for its owner, who orders it among others on their way into a library (CR 401.4): each is
/// revealed (CR 701.20a), from their hand or from the battlefield.
fn card_of(o: &mut Out, f: &mut For<'_>, slot: u16) {
    let s = EmitStore::regions(f.g)
        .slots
        .get(usize::from(slot))
        .copied();
    if let Some(card) = s.map(|s| s.card).filter(|&c| c != 0) {
        o.int("card", i64::from(card));
        f.defs.saw(card);
    }
}

/// Whether the open question is which card goes into a library next (CR 401.4).
fn ordering(g: &mut St) -> bool {
    let top = EmitStore::regions(g).control.top;
    choose_frame::placed(g, top).is_some_and(|x| x.object.is_none())
}

/// The slot of the object that option `n` of the open question about `topic` picks, if it picks one.
pub(super) fn offered(g: &mut St, topic: Topic, n: u32) -> Option<u16> {
    match topic {
        Topic::Plain if !placing(g) => None,
        Topic::Target | Topic::Plain => match legal_operand::target(n) {
            Ref::Object(slot) => Some(slot),
            Ref::Seat(_) => None,
        },
        Topic::Hand | Topic::Permanent | Topic::StateBased => object_base(g, topic)
            .and_then(|base| n.checked_sub(base))
            .and_then(|s| u16::try_from(s).ok()),
        // CR 701.23a: a library choice's operand is the slot itself.
        Topic::Library => u16::try_from(n).ok(),
        _ => None,
    }
}

/// Whether the open question is what an entering object attacks or enchants (CR 508.4, 303.4f): its options are players
/// and permanents, as those of a target are.
fn placing(g: &mut St) -> bool {
    let top = EmitStore::regions(g).control.top;
    choose_frame::placed(g, top).is_some()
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
