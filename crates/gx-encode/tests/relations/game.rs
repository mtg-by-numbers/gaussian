//! The shared real-game driver of `tests/relations.rs`, `tests/rows2.rs` and `tests/rows4.rs`:
//! a four-seat Commander game of `gx-bench::real_cmdr`'s decks, stepped by a
//! fixed seeded policy that attacks, blocks and casts often, so combat and
//! stack targets show up early.

// Each test binary that includes this file calls part of it.
#![allow(dead_code)]

use gx_bench::real_cmdr::RealCmdr;
use gx_core::control::commander;
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, class, class_of};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;

pub type St = n4::Store;
pub type Dv = n4::Derived;
pub const N: usize = n4::N;

struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// A Commander game of the four real decks, driven by a fixed seeded policy
/// that attacks and blocks often (as `tests/conformance.rs` seats it).
pub struct Game<'c> {
    pub g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    c: &'c RealCmdr,
    rng: Gen,
}

impl<'c> Game<'c> {
    pub fn start(c: &'c RealCmdr, seed: u64) -> (Self, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Game {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            c,
            rng: Gen(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
        };
        let decks: [&[u16]; N] = core::array::from_fn(|i| c.decks[i].as_slice());
        let lists: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&c.commanders[i]));
        let setup = Setup {
            decks: &decks,
            life: commander::starting_life(0, N).unwrap_or(40),
            format: 0,
        };
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &c.book, &mut *w.x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
            commander::start_with(&mut cx, &setup, &lists, Options { autopay: true })
                .expect("start");
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &c.book, &mut *w.x);
        let o = step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env)
            .expect("first step");
        let Outcome::Decision(d) = o else {
            panic!("no first decision: {o:?}")
        };
        (w, d)
    }

    pub fn codes(&mut self, d: &Decision) -> Vec<u32> {
        if let Some(c) = legal::posed(&*self.x, &*self.g, d) {
            return c.to_vec();
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.c.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else {
            return Vec::new();
        };
        let mut out = vec![0u32; usize::from(d.count)];
        let mut sink = legal::Sink::all(&mut out);
        legal::enumerate(&mut cx, f, d.kind, &mut sink);
        out
    }

    /// Keep; a land, else a spell or an ability; attack and block most of
    /// the time; pay in listed order; any other choice at random.
    pub fn choose(&mut self, d: &Decision, codes: &[u32]) -> u16 {
        let find = |c: u8| codes.iter().position(|&x| class_of(x) == c);
        let pick = |rng: &mut Gen, c: u8| {
            let all: Vec<usize> = (0..codes.len())
                .filter(|&i| class_of(codes[i]) == c)
                .collect();
            (!all.is_empty()).then(|| all[rng.below(all.len())])
        };
        let i = match d.kind {
            DecisionKind::Mulligan => find(class::KEEP),
            DecisionKind::Priority => find(class::SPECIAL).or_else(|| match self.rng.below(4) {
                0 | 1 => pick(&mut self.rng, class::CAST),
                2 => pick(&mut self.rng, class::ACTIVATE),
                _ => None,
            }),
            DecisionKind::Choose if d.topic == Topic::Mana => {
                find(class::DONE).or_else(|| find(class::MANA))
            }
            DecisionKind::DeclareAttackers if self.rng.below(4) != 0 => {
                pick(&mut self.rng, class::ATTACK)
            }
            DecisionKind::DeclareBlockers if self.rng.below(3) != 0 => {
                pick(&mut self.rng, class::BLOCK)
            }
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => find(class::DONE),
            DecisionKind::TriggerOrder => Some(0),
            DecisionKind::Choose => Some(self.rng.below(codes.len())),
        };
        i.unwrap_or(0) as u16
    }

    pub fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.c.book, &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .expect("apply")
    }

    pub fn turn(&self) -> u32 {
        self.g.turn_plan.turn_no
    }
}
