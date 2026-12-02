//! A real four-seat Commander game of `gx-bench::real_cmdr`'s decks, driven
//! by `gx_policy::answer`. The shape is `gx-encode`'s conformance driver; the
//! policy here is a `Policy`, not a hand-written chooser.

use gx_bench::real::Missing;
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, commander, step};
use gx_core::legal;
use gx_policy::Policy;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;

pub type St = n4::Store;
pub type Dv = n4::Derived;
pub const N: usize = n4::N;

/// Decisions after which a game that has not ended fails the test (a game
/// of these decks ends far sooner; a loop does not).
pub const MAX_DECISIONS: u64 = 400_000;

/// The real Commander decks; a missing release fails the test with the
/// reason (the encode conformance test skips: a policy test must not).
pub fn load() -> RealCmdr {
    match real_cmdr::load() {
        Ok(c) => c,
        Err(Missing::Absent) => panic!(
            "the real Commander decks are absent, so no game was played: {}",
            gx_front::ogram::ABSENT
        ),
        Err(Missing::Broken(e)) => panic!("{e}"),
    }
}

/// One game's store, derived data and scratch.
pub struct Game<'c> {
    pub g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    c: &'c RealCmdr,
}

impl<'c> Game<'c> {
    /// A Commander game of `c`'s decks at `seed`, stepped to its first
    /// decision.
    pub fn start(c: &'c RealCmdr, seed: u64) -> (Self, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Game {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            c,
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

    /// The posed decision's legal list.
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

    /// Answers `d` with action `i`.
    pub fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.c.book, &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .expect("apply")
    }

    /// The turn number.
    pub fn turn(&self) -> u32 {
        self.g.turn_plan.turn_no
    }
}

/// What a played game left behind.
#[derive(Debug, PartialEq, Eq)]
pub struct Played {
    /// Each seat's answers, in the order it gave them.
    pub answers: [Vec<u16>; N],
    /// Every `(answering seat, answer)`, in order.
    pub order: Vec<(u8, u16)>,
    /// The turn the game ended in.
    pub turn: u32,
}

/// Plays `seed` to its end with one policy per seat, each reset for the
/// game first. Every call to `answer` runs armed: any allocation in it
/// fails the test.
pub fn play<P: Policy>(c: &RealCmdr, seed: u64, pols: &mut [P; N]) -> Played {
    for (s, p) in pols.iter_mut().enumerate() {
        p.reset(seed, s as u8);
    }
    let (mut w, mut d) = Game::start(c, seed);
    let mut ordinal = [0u32; N];
    let mut played = Played {
        answers: Default::default(),
        order: Vec::new(),
        turn: 0,
    };
    for _ in 0..MAX_DECISIONS {
        let codes = w.codes(&d);
        let seat = usize::from(d.answerer);
        let cx = gx_policy::Ctx {
            seed,
            seat: d.answerer,
            ordinal: ordinal[seat],
            turn: w.turn(),
        };
        let armed = gx_alloc::check::arm();
        let i = gx_policy::answer(&mut pols[seat], &mut *w.g, None, &d, &codes, &cx);
        assert_eq!(
            armed.disarm(),
            0,
            "seed {seed}: an allocation inside answer"
        );
        assert!(
            usize::from(i) < codes.len().max(1),
            "an index below the list"
        );
        ordinal[seat] += 1;
        played.answers[seat].push(i);
        played.order.push((d.answerer, i));
        match w.apply(&d, i) {
            Outcome::Decision(next) => d = next,
            Outcome::Over => {
                played.turn = w.turn();
                return played;
            }
            Outcome::Halt(k) => panic!(
                "seed {seed}: halted at {k:?} after {} decisions",
                played.order.len()
            ),
        }
    }
    panic!(
        "seed {seed}: no end after {MAX_DECISIONS} decisions (turn {})",
        w.turn()
    );
}
