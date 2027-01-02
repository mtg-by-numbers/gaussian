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

use gx_core::legal::{class, class_of};
use gx_encode::facts::CardFacts;
use gx_policy::registry::Baseline;
use gx_policy::{Attach, Ctx, Policy};
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use super::{Answer, N, Session, State, multi};
use crate::view;

/// The most ids one advised declaration holds.
const ADVICE: usize = 256;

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
        let extra = if d.kind == gx_core::control::DecisionKind::DeclareAttackers {
            self.attacks.len() as u32
        } else {
            0
        };
        let ordinal = self
            .ordinals
            .get(usize::from(seat) % N)
            .copied()?
            .wrapping_add(extra);
        // The option list is the session's and the policy answers over its
        // own store: lend the codes to the call and take them back, so no
        // decision's list is copied when the engine's order already matches
        // the wire. Where an option names a hidden or drawn-number object,
        // native bots get the wire's `told_order` so both see the same
        // options in the same order. Nothing returns early while `codes` are
        // out (the `?` above is before the take).
        let buffered = self.attacking() && !self.attacks.is_empty();
        let codes = if buffered {
            let State::Posed(p) = &self.state else {
                return None;
            };
            let p = p.clone();
            let chosen = self.attacks.clone();
            self.remaining_attacks(&p, &chosen)
        } else {
            let State::Posed(p) = &mut self.state else {
                return None;
            };
            core::mem::take(&mut p.codes)
        };
        let ordered = crate::view::told_order(&mut self.g, &self.nums, seat, &d, &codes);
        let list = ordered.as_deref().unwrap_or(&codes);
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
        let i = gx_policy::answer_with_facts(policy, &mut *self.g, chars, &d, list, &cx, attach);
        let id = list.get(usize::from(i)).or(list.first()).copied();
        if !buffered && let State::Posed(p) = &mut self.state {
            p.codes = codes;
        }
        Some(Answer {
            tag,
            ids: vec![id?],
        })
    }

    /// What `policy` would answer for seat `seat` at the posed decision, as
    /// the option ids that seat was told, which [`Session::answer`] takes:
    /// one id, or those of a declaration as far as they are listed now, its
    /// `done` last. The declaration is played on this session and taken back,
    /// so the game, the record and the seats' lines do not change. `None`
    /// when the decision is not that seat's, or asks for an amount of a
    /// division the session puts in an order of its own (`session::divide`):
    /// the policy answers the engine's order.
    pub fn advise(
        &mut self,
        seat: u8,
        policy: &mut Baseline,
        facts: Option<&CardFacts>,
    ) -> Option<Vec<u32>> {
        let kind = self.posed()?.decision.kind;
        if self.sharing().is_some_and(|s| s.own) {
            return None;
        }
        let mut codes = self.native_choose_with(seat, policy, facts)?.ids;
        if multi(kind) {
            let snap = self.snap();
            self.advise_rest(seat, policy, facts, &mut codes);
            self.restore(snap);
        }
        let p = self.posed()?.clone();
        let p = self.as_attacking(&p);
        let listed = codes.iter().take_while(|&&c| p.index_of(c).is_some());
        let codes: Vec<u32> = listed.copied().collect();
        Some(view::ids_of(&mut self.g, &self.nums, seat, &p, &codes))
    }

    /// The rest of a declaration that begins with `codes`, one id after the
    /// other on this session, which the caller restores.
    fn advise_rest(
        &mut self,
        seat: u8,
        policy: &mut Baseline,
        facts: Option<&CardFacts>,
        codes: &mut Vec<u32>,
    ) {
        // Attackers the session buffers are added to its own list: the
        // engine would take them in slot order only (`session::attack`).
        let buffered = self.attacking();
        let Some(kind) = self.posed().map(|p| p.decision.kind) else {
            return;
        };
        while let Some(&code) = codes.last().filter(|_| codes.len() < ADVICE) {
            if buffered {
                if class_of(code) == class::DONE {
                    break;
                }
                self.attacks.push(code);
            } else if self.apply_one(seat, kind, code).is_err() {
                codes.pop();
                break;
            }
            let same = matches!(&self.state, State::Posed(p)
                if p.decision.answerer == seat && p.decision.kind == kind);
            let next = same.then(|| self.native_choose_with(seat, policy, facts));
            match next.flatten() {
                Some(a) => codes.extend(a.ids),
                None => break,
            }
        }
    }
}
