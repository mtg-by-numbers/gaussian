//! The canonical `UNLESS` election of an "unless you pay" ask (CR 118.12,
//! 702.21a), for `CanonSession`.
//!
//! The engine marks such an ask: its `PAY` `Choose` frame carries
//! `gx_core::control::choose::UNLESS` (`choose::is_unless`), set by
//! `gx-compile`'s `PAY_UNLESS` ask bit and by the ward routine. The contract
//! (`canon.rs` "Arrange, division and unless") poses it as `kind::UNLESS` with
//! `PAY` for yes and `DECLINE` for no, purpose 0; the payment a `PAY` leads to
//! is the ordinary mana window, unchanged. An ordinary "you may pay" ask is
//! still a `CHOOSE` of `YES` / `NO` (`canon_decisions.rs`).

use gx_core::control::{Decision, DecisionKind, Outcome, StepError, Topic, choose};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, kind, pack};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};

impl<P: Program> CanonSession<'_, P> {
    /// Whether `d` is the election of an "unless you pay" payment (CR 118.12).
    pub(super) fn is_unless_ask(&mut self, d: &Decision) -> bool {
        if d.kind != DecisionKind::Choose || d.topic != Topic::YesNo {
            return false;
        }
        let r = EmitStore::regions(self.g);
        choose::is_unless(r.frames, r.control.used, d.frame)
    }

    /// Poses the election as `UNLESS` (`PAY` / `DECLINE`, purpose 0) and applies
    /// the pick as the engine's yes (1) or no (0).
    pub(super) fn handle_unless(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        self.cands.clear();
        for (i, &c) in buf[..n].iter().enumerate() {
            let code = match decode(c) {
                Action::Choose { n: 0 } => pack(act::DECLINE, 0, 0, 0, 0),
                Action::Choose { n: 1 } => pack(act::PAY, 0, 0, 0, 0),
                Action::Mana { .. } => continue,
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "unexpected unless code");
                    return Ok(Outcome::Decision(d));
                }
            };
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        let Some(ch) = self.pose_canon(d.answerer, kind::UNLESS, 0) else {
            return Ok(Outcome::Decision(d));
        };
        self.apply_native(&d, ch.native_idx)
    }
}
