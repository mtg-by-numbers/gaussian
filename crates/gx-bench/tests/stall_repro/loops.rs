//! A game that looped, replayed: a cast whose payment failed was rolled back
//! and offered again unchanged, for ever, until the cost order was fixed.

use gx_bench::real::Missing;
use gx_bench::real_cmdr::RealCmdr;
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, commander, step};
use gx_core::legal;
use gx_policy::Fixed;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

/// Decisions after which a game that has not ended fails the test (a game of
/// these decks ends far sooner; a loop does not).
const MAX_DECISIONS: u64 = 400_000;
/// Turns after which a game that has not ended is stopped (a cap, not a failure).
const TURN_CAP: u32 = 40;

/// One game's store, derived data and scratch.
struct Game<'c> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    c: &'c RealCmdr,
}

impl<'c> Game<'c> {
    /// A Commander game of `c`'s decks at `seed`, stepped to its first decision.
    fn start(c: &'c RealCmdr, seed: u64, autopay: bool) -> (Self, Decision) {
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
            commander::start_with(&mut cx, &setup, &lists, Options { autopay }).expect("start");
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
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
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

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.c.book, &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .expect("apply")
    }
}

/// Plays `seed` under one `Fixed` policy per seat to its end or [`TURN_CAP`];
/// returns the turn it stopped at. A game past [`MAX_DECISIONS`] panics.
fn play(c: &RealCmdr, seed: u64, autopay: bool, commander: bool) -> u32 {
    let mut pols: [Fixed; N] = core::array::from_fn(|_| {
        if commander {
            Fixed::commander()
        } else {
            Fixed::plain()
        }
    });
    for (s, p) in pols.iter_mut().enumerate() {
        gx_policy::Policy::reset(p, seed, s as u8);
    }
    let (mut w, mut d) = Game::start(c, seed, autopay);
    let mut ordinal = [0u32; N];
    let mut n = 0u64;
    loop {
        n += 1;
        assert!(n < MAX_DECISIONS, "seed {seed}: no end after {n} decisions");
        let turn = w.g.turn_plan.turn_no;
        if turn > TURN_CAP {
            return turn;
        }
        let codes = w.codes(&d);
        let seat = usize::from(d.answerer);
        let cx = gx_policy::Ctx {
            seed,
            seat: d.answerer,
            ordinal: ordinal[seat],
            turn,
        };
        let i = gx_policy::answer(&mut pols[seat], &mut *w.g, None, &d, &codes, &cx);
        ordinal[seat] += 1;
        match w.apply(&d, i) {
            Outcome::Decision(next) => d = next,
            Outcome::Over => return w.g.turn_plan.turn_no,
            Outcome::Halt(k) => panic!("seed {seed}: halted at {k:?} after {n} decisions"),
        }
    }
}

/// Before a required cost's sacrifice was paid after the mana (CR 601.2g,
/// 601.2h), seed 5 of the `fixed` policy over the real Commander decks
/// sacrificed the only source of a spell's red mana, the cast was rolled back
/// as illegal, and the same cast was offered and chosen again for 400000
/// decisions. That seed, with and without automatic payment, must now end its
/// game or reach the turn cap; `play` panics on a game that does neither.
#[test]
fn a_cast_the_mana_cannot_pay_is_not_offered_again_forever() {
    let c = match gx_bench::real_cmdr::load() {
        Ok(c) => c,
        Err(Missing::Absent) => {
            println!("stall_repro: SKIP: card data is absent");
            return;
        }
        Err(e) => panic!("{e:?}"),
    };
    for commander in [true, false] {
        for autopay in [false, true] {
            let turn = play(&c, 5, autopay, commander);
            println!("commander={commander} autopay={autopay} seed 5: turn {turn}");
            assert!(turn > 1, "the game played its turns");
        }
    }
}

/// Before an "up to" target left unchosen passed the cast's target check (CR
/// 601.2c: zero to N targets is a legal announcement), seed 5 of the `fixed`
/// policy over the real Commander decks answered `DONE` at a spell's only,
/// optional target; the check read the unchosen target as illegal, the cast
/// was rolled back and offered again, and the same two decisions repeated
/// for 400000 decisions. Both policies, payment posed, must now end the game
/// or reach the turn cap.
#[test]
fn a_cast_with_its_up_to_target_left_unchosen_is_not_rolled_back() {
    let c = match gx_bench::real_cmdr::load() {
        Ok(c) => c,
        Err(Missing::Absent) => {
            println!("stall_repro: SKIP: card data is absent");
            return;
        }
        Err(e) => panic!("{e:?}"),
    };
    for commander in [true, false] {
        let turn = play(&c, 5, false, commander);
        println!("commander={commander} autopay=false seed 5: turn {turn}");
        assert!(turn > 1, "the game played its turns");
    }
}
