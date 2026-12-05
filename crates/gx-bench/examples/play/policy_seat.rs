//! A policy seat (`policy = "<registry name>"`): one seat answered by a bot of
//! the run's `gx_policy::Policies`, in the paired harness's way
//! (`gx-run/src/pair/arm.rs`): `chars` pulled when `Info::needs_chars`, the
//! name shortlist and the printed card facts attached, and
//! `Ctx::seed = decision_seed(game seed, seat, ordinal)` (`docs/seeding.md`).
//!
//! The bench world keeps its store private and lends it shared
//! (`RealWorld::posed`), while a policy reads the store through `&mut`
//! (`EmitStore`). The seat therefore keeps a copy of the store and of
//! `derived`, taken by a copy of bytes into boxes made once per game: the
//! answer is a function of the live position, and the live game is untouched.
//! The call itself (the `chars` pull and `choose`) runs under the allocation
//! check, since a `Policy` may not allocate in `choose`.

use gx_bench::transition::n4::RealWorld;
use gx_core::control::Decision;
use gx_encode::facts::CardFacts;
use gx_policy::seed::decision_seed;
use gx_policy::{Attach, Ctx, Policies, Policy, answer_with_facts};
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived, Store};
use gx_view::derive::Buffer;

/// One bot's seat over one game.
pub struct PolicySeat {
    pol: Box<dyn Policy + Send>,
    name: &'static str,
    needs_chars: bool,
    /// The seat's decisions so far: the decision seed's ordinal.
    ord: u32,
    g: Box<Store>,
    d: Box<Derived>,
    x: Box<Scratch>,
}

/// What one answer cost: the index, and the allocations the call made.
pub struct Answer {
    pub index: u16,
    pub allocs: u32,
}

impl PolicySeat {
    /// A seat of the policy `name` of `policies`, or `None` when it has none.
    pub fn new(policies: &Policies, name: &str) -> Option<Self> {
        let pol = policies.make(name)?;
        let info = pol.info();
        Some(PolicySeat {
            name: info.name,
            needs_chars: info.needs_chars,
            pol,
            ord: 0,
            g: Box::new(Store::EMPTY),
            d: Box::new(Derived::ZERO),
            x: Box::new(Scratch::ZERO),
        })
    }

    /// The registry name the seat is labelled by.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Starts a game: `seed` is the game seed, `seat` the seat position.
    pub fn reset(&mut self, seed: u64, seat: u8) {
        self.pol.reset(seed, seat);
        self.ord = 0;
    }

    /// The index of `d`'s legal list the policy answers with.
    pub fn answer(
        &mut self,
        w: &mut RealWorld,
        d: &Decision,
        facts: &CardFacts,
        seed: u64,
    ) -> Answer {
        let mut codes = [0u32; 512];
        let (g, dv, program, n) = w.posed(d, &mut codes);
        *self.g = *g;
        *self.d = *dv;
        let codes = &codes[..n];
        let cx = Ctx {
            seed: decision_seed(seed, d.answerer, u64::from(self.ord)),
            seat: d.answerer,
            ordinal: self.ord,
            turn: self.g.turn_plan.turn_no,
        };
        self.ord = self.ord.saturating_add(1);
        let armed = gx_alloc::check::arm();
        let chars = if self.needs_chars {
            match gx_view::chars::pull(&*self.g, &mut *self.d, &program, &mut *self.x) {
                Ok(_) => Some(self.d.view()),
                Err(_) => None,
            }
        } else {
            None
        };
        let attach = Attach {
            names: program.choosable_names(),
            facts: Some(facts),
        };
        let index = answer_with_facts(&mut *self.pol, &mut *self.g, chars, d, codes, &cx, attach);
        Answer {
            index,
            allocs: armed.disarm(),
        }
    }
}
