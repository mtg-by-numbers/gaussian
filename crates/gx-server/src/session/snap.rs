//! `gx-server::session::snap`: the snapshot an answer restores on refusal.
//!
//! Nothing here is kept across transitions: a snapshot is taken before an
//! answer is applied and dropped once the answer is recorded and published
//! (18 "Write order": a failed append, or a refused id, leaves the session as
//! it was).
//!
//! Design: [18-production-service.md](../../../../docs/hld/18-production-service.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_core::control::{Decision, Env, StoreRng};
use gx_core::legal;
use gx_view::ce::part::Program;

use crate::view::Numbers;

use super::{Collect, Dealt, Dv, N, Session, St, State};

/// What an answer restores on refusal.
pub(super) struct Snap {
    pub(super) g: Box<St>,
    d: Box<Dv>,
    answers: usize,
    leaves: usize,
    log: Collect,
    nums: Numbers,
    state: State,
    decisions: u64,
    asked: [u32; N],
    shares: Vec<u32>,
    attacks: Vec<u32>,
    ordinals: [u32; N],
    prev: Option<Decision>,
    dealt: Option<Dealt>,
    deferred: u8,
}

impl<P: Program> Session<P> {
    /// The session's state before an answer, to restore on a refusal.
    pub(super) fn snap(&self) -> Snap {
        let mut g = Box::new(St::EMPTY);
        *g = *self.g;
        let mut d = Box::new(Dv::ZERO);
        *d = *self.d;
        Snap {
            g,
            d,
            answers: self.answers.len(),
            leaves: self.leaves.len(),
            log: self.log.clone(),
            nums: self.nums.clone(),
            state: self.state.clone(),
            decisions: self.decisions,
            asked: self.asked,
            shares: self.shares.clone(),
            attacks: self.attacks.clone(),
            ordinals: self.ordinals,
            prev: self.prev,
            dealt: self.dealt.clone(),
            deferred: self.deferred,
        }
    }

    /// Puts snapshot `s` back: the store, `derived`, the record's place, the
    /// state and the counters.
    pub(super) fn restore(&mut self, s: Snap) {
        *self.g = *s.g;
        *self.d = *s.d;
        self.answers.truncate(s.answers);
        self.leaves.truncate(s.leaves);
        self.log = s.log;
        self.nums = s.nums;
        self.state = s.state;
        self.decisions = s.decisions;
        self.asked = s.asked;
        self.shares = s.shares;
        self.attacks = s.attacks;
        self.ordinals = s.ordinals;
        self.prev = s.prev;
        self.dealt = s.dealt;
        self.deferred = s.deferred;
        // A store copied in place clears the legal list's tag (04 "Flow").
        let mut src = StoreRng;
        let env = Env::new(&mut src, &self.prog, &mut *self.x);
        legal::clear_tag(env.legal_tag);
    }
}
