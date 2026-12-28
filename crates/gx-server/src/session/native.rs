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

use gx_encode::facts::CardFacts;
use gx_policy::registry::Baseline;
use gx_policy::{Attach, Ctx, Policy};
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use super::{Answer, N, Session, State};

impl<P: Program> Session<P> {
    /// Whether seat `seat` reads no wire line (a native seat the host muted,
    /// [`Session::mute`]): `publish` builds it no `update` and no `decision`,
    /// and so does not advance what it was sent of each card.
    pub(super) fn quiet(&self, seat: u8) -> bool {
        self.muted & 1u8.checked_shl(u32::from(seat)).unwrap_or(0) != 0
    }

    /// The answer of native policy `policy` for seat `seat`, when the
    /// posed decision is that seat's; `None` otherwise. Nothing changes in
    /// the session: apply the answer with [`Session::answer`].
    pub fn native_choose(&mut self, seat: u8, policy: &mut Baseline) -> Option<Answer> {
        self.native_choose_with(seat, policy, None)
    }

    /// [`Session::native_choose`] with the printed card facts `facts`
    /// attached to the decision (`gx_policy::Attach`), as a search seat
    /// that walks with `hbot` answers its base (`session::search`).
    pub fn native_choose_with(
        &mut self,
        seat: u8,
        policy: &mut Baseline,
        facts: Option<&CardFacts>,
    ) -> Option<Answer> {
        let tag = self.tag()?;
        let State::Posed(p) = &mut self.state else {
            return None;
        };
        let d = p.decision;
        if d.answerer != seat {
            return None;
        }
        let ordinal = self.ordinals.get(usize::from(seat) % N).copied()?;
        // The option list is the session's and the policy answers over its
        // own store: lend the codes to the call and take them back, so no
        // decision's list is copied. Nothing returns early while they are
        // out (the `?` above is before the take).
        let codes = core::mem::take(&mut p.codes);
        let pulled = policy.info().needs_chars && self.pull_chars();
        let cx = Ctx {
            seed: self.setup.seed,
            seat,
            ordinal,
            turn: EmitStore::regions(&mut *self.g).turn_plan.turn_no,
        };
        let chars = pulled.then(|| self.d.view());
        let attach = Attach {
            names: self.prog.choosable_names(),
            facts,
        };
        let i = gx_policy::answer_with_facts(policy, &mut *self.g, chars, &d, &codes, &cx, attach);
        let id = codes.get(usize::from(i)).or(codes.first()).copied();
        if let State::Posed(p) = &mut self.state {
            p.codes = codes;
        }
        Some(Answer {
            tag,
            ids: vec![id?],
        })
    }
}
