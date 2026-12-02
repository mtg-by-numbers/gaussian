//! Minimal real four-seat Commander game loop reused from BP2's game harness
//! (`tests/game/harness.rs`), supporting both `answer` and `answer_with`.

use gx_bench::real::Missing;
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, commander, step};
use gx_core::legal;
use gx_policy::Policy;
use gx_policy::obs::Sink;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;

pub type St = n4::Store;
pub type Dv = n4::Derived;
pub const N: usize = n4::N;

const MAX_DECISIONS: u64 = 400_000;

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

pub struct Game<'c> {
    pub g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    c: &'c RealCmdr,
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

#[derive(Debug, PartialEq, Eq)]
pub struct Played {
    pub answers: [Vec<u16>; N],
    pub order: Vec<(u8, u16)>,
    pub turn: u32,
}

fn run_loop<P: Policy>(
    c: &RealCmdr,
    seed: u64,
    pols: &mut [P; N],
    mut ask: impl FnMut(&mut P, &mut St, &Decision, &[u32], &gx_policy::Ctx) -> u16,
) -> Played {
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
        let i = ask(&mut pols[seat], &mut w.g, &d, &codes, &cx);
        assert_eq!(armed.disarm(), 0, "seed {seed}: allocation inside answer");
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
    panic!("seed {seed}: no end after {MAX_DECISIONS} decisions");
}

pub fn play_plain<P: Policy>(c: &RealCmdr, seed: u64, pols: &mut [P; N]) -> Played {
    run_loop(c, seed, pols, |p, g, d, codes, cx| {
        gx_policy::answer(p, g, None, d, codes, cx)
    })
}

pub fn play_with<P: Policy, K: Sink>(
    c: &RealCmdr,
    seed: u64,
    pols: &mut [P; N],
    sink: &mut K,
) -> Played {
    run_loop(c, seed, pols, |p, g, d, codes, cx| {
        gx_policy::answer_with::<_, _, K>(p, g, None, d, codes, cx, sink)
    })
}
