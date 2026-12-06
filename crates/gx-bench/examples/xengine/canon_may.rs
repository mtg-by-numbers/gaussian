//! "You may pay" in a resolving spell, and the single kicker ask, for
//! `CanonSession` (split out of `canon_decisions.rs`, which is at its line
//! budget).
//!
//! The contract is gorge's canonical form, taken from its decision sequence:
//!
//! * A payment a resolving spell offers ("you may discard a card; if you do,
//!   ...") is an `UnlessCost$` ask in gorge, posed as a `KModes` ask: MODE 0
//!   pays, MODE 1 declines. gaussian's ask is a plain `PAY` `Choose` of YES /
//!   NO (`choose::kind::PAY`, no `choose::UNLESS` bit; the `UNLESS` ones are
//!   `UNLESS` decisions, `canon_unless.rs`), so the spell's own pay ask is
//!   encoded as MODE 0 (yes) and MODE 1 (no). A triggered or activated
//!   ability's pay ask stays YES / NO: gorge poses those as trigger-cost asks.
//! * Gorge offers a kicked cast as a second cast option with the same
//!   canonical code as the plain cast, which its priority listing drops (the
//!   plain cast's payment action covers it), so a kicker is never a canonical
//!   decision there. The adapter answers gaussian's kicker ask itself, with
//!   "no", and poses nothing (CR 601.2b, 702.33a).

use std::mem::offset_of;

use gx_core::control::{Decision, FrameKind, Topic, cast, choose, frame_at};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, pack};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::EmitStore;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};

impl<P: Program> CanonSession<'_, P> {
    /// Whether `d` is a plain pay ask (CR 118.1, 608.2c) of the spell now
    /// resolving: the one gorge poses as a mode pick, not as YES / NO.
    pub(super) fn is_spell_pay_ask(&mut self, d: &Decision) -> bool {
        let r = EmitStore::regions(self.g);
        let Some(f) = frame_at(r.frames, r.control.used, d.frame) else {
            return false;
        };
        let ck = (f.kind == FrameKind::Choose)
            .then(|| {
                r.frames
                    .get(usize::from(f.at) + offset_of!(FrameChoose, ckind))
                    .copied()
            })
            .flatten();
        let plain = ck.is_some_and(|c| c & 0x0f == choose::kind::PAY && c & choose::UNLESS == 0);
        // A stack object with no source is a spell; an ability names its source.
        plain
            && zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
                .first()
                .and_then(|&sl| r.slots.get(usize::from(sl)))
                .is_some_and(|s| s.stack_source == 0)
    }

    /// Fills the candidate scratch for a spell's pay ask: MODE 0 for yes (pay),
    /// MODE 1 for no (decline), as gorge's `unless_pay` ask lists them.
    pub(super) fn encode_spell_pay(&mut self, codes: &[u32]) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let v = match decode(c) {
                Action::Choose { n: 1 } => 0,
                Action::Choose { n: 0 } => 1,
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "unexpected pay ask code");
                    return None;
                }
            };
            self.cands.push(Cand {
                code: pack(act::MODE, 0, 0, v, 0),
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    /// The listing position of "no" when `d` is a single kicker's ask, which
    /// the adapter answers itself (see the module comment); `None` otherwise.
    pub(super) fn kick_declined(&mut self, d: &Decision, codes: &[u32]) -> Option<u16> {
        if d.topic != Topic::Announce {
            return None;
        }
        let f = self.frame_ref(d.frame)?;
        if f.kind != FrameKind::Cast || f.pc == cast::stage::DIVIDE {
            return None;
        }
        let part = {
            let r = EmitStore::regions(self.g);
            *r.frames
                .get(usize::from(f.at) + offset_of!(CastFrame, part))?
        };
        if part != 0 || !self.book.has_casting() {
            return None;
        }
        let (card, face, _) = self.cast_face(f)?;
        if !self.book.casting(card, face).iter().any(|c| c.kicker()) {
            return None;
        }
        let yes_no = codes.len() == 2
            && codes
                .iter()
                .all(|&c| matches!(decode(c), Action::Choose { n: 0 | 1 }));
        yes_no.then(|| {
            codes
                .iter()
                .position(|&c| matches!(decode(c), Action::Choose { n: 0 }))
                .map(|i| i as u16)
        })?
    }
}
