//! `gx-server::session::native`: a native seat answers from its own view.
//!
//! A native seat is a `gx_policy` baseline. It never reads a wire line: the
//! session builds the seat view of the posed decision's answerer, fills the
//! policy's `Ctx` (the table seed, the seat, the seat's decision ordinal
//! kept here, the turn) and calls `gx_policy::answer` over its own store.
//! The answer is one option id, applied like any other answer (checked
//! against the listed options, recorded, published). A native seat is
//! server-side only, and only a masked `Policy` fits: the type takes a
//! `SeatView`, so no hidden card is reachable.
//!
//! Design: `docs/hld/00-overview.md` (module map rows `gx-server`,
//! `gx-policy`).

use gx_policy::registry::Baseline;
use gx_policy::{Ctx, Policy};
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use super::{Answer, N, Session, State};

impl<P: Program> Session<P> {
    /// The answer of native policy `policy` for seat `seat`, when the
    /// posed decision is that seat's; `None` otherwise. Nothing changes in
    /// the session: apply the answer with [`Session::answer`].
    pub fn native_choose(&mut self, seat: u8, policy: &mut Baseline) -> Option<Answer> {
        let State::Posed(p) = &self.state else {
            return None;
        };
        let d = p.decision;
        if d.answerer != seat {
            return None;
        }
        let codes = p.codes.clone();
        let pulled = policy.info().needs_chars && self.pull_chars();
        let cx = Ctx {
            seed: self.setup.seed,
            seat,
            ordinal: self.ordinals.get(usize::from(seat) % N).copied()?,
            turn: EmitStore::regions(&mut *self.g).turn_plan.turn_no,
        };
        let chars = pulled.then(|| self.d.view());
        let i = gx_policy::answer_with_names(
            policy,
            &mut *self.g,
            chars,
            &d,
            &codes,
            &cx,
            self.prog.choosable_names(),
        );
        let id = codes.get(usize::from(i)).or(codes.first())?;
        Some(Answer {
            tag: d.tag,
            ids: vec![*id],
        })
    }
}
