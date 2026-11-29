//! Review fixes in the session (REVIEW-main-c078104 F34): the event-stream
//! hash is the `Full` journal's `gxchain64` (gx-log), kept exact across an
//! engine rollback that reaches events already published (CR 734); a
//! decision listed again on a tag miss holds only what the frame listed.
//! Skips, saying so, when the card release is absent.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Options};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_log::log::FullRing;
use gx_server::bot::Policy;
use gx_server::posed;
use gx_server::session::{Dv, N, Scratch, Session, St};
use gx_server::wire;
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;

/// The engine driven directly under the `Full` journal into gx-log's ring.
struct Direct {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    ring: FullRing,
    prog: RealBook,
}

impl Direct {
    fn new(prog: RealBook, setup: &gx_server::session::Setup) -> (Self, Outcome) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(setup.seed));
        let mut me = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            ring: FullRing::new(),
            prog,
        };
        let decks: Vec<&[u16]> = setup.decks.iter().map(Vec::as_slice).collect();
        let gs = game::Setup {
            decks: &decks,
            life: setup.life,
            format: setup.format,
        };
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &me.prog, &mut *me.x);
            let mut cx = Ctx::<Full, FullRing, St, StoreRng>::new(
                &mut me.g,
                &mut me.d,
                &mut me.ring,
                &mut env,
            );
            game::start_with(
                &mut cx,
                &gs,
                Options {
                    autopay: setup.autopay,
                },
            )
            .expect("start");
        }
        let o = me.engine(None);
        (me, o)
    }

    fn engine(&mut self, answer: Option<(u32, u16)>) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        match answer {
            None => step::<Full, FullRing, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.ring,
                &mut env,
            ),
            Some((t, i)) => apply::<Full, FullRing, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.ring,
                &mut env,
                t,
                i,
            ),
        }
        .expect("engine")
    }

    fn pose(&mut self, d: Decision) -> posed::Posed {
        posed::pose(&mut self.g, &mut self.d, &mut self.x, &self.prog, d)
    }
}

fn decision(o: Outcome) -> Option<Decision> {
    match o {
        Outcome::Decision(d) => Some(d),
        _ => None,
    }
}

/// F34: the session's chain equals the `Full` journal ring's `gxchain64`
/// hash after every answer of a whole bot game, rollbacks of casts that
/// span published decisions included (CR 734, 601.2).
#[test]
fn the_session_chain_is_the_full_rings_after_every_answer() {
    let Some((book, names, setup)) =
        gx_server::real::bench_game(gx_server::real::SEED, false).unwrap_or_else(|e| panic!("{e}"))
    else {
        println!("fx_session: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let (book2, _, _) = gx_server::real::bench_game(gx_server::real::SEED, false)
        .ok()
        .flatten()
        .expect("second load");
    let mut s = Session::new(book, names, setup.clone()).unwrap_or_else(|e| panic!("{e}"));
    let (mut e, o) = Direct::new(book2, &setup);
    let mut dec = decision(o);
    assert_eq!(s.chain(), e.ring.hash(), "after the first step");
    let mut bots: [Policy; N] = core::array::from_fn(|_| Policy::fixed());
    let mut answered = 0u32;
    while answered < 4000 {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|er| panic!("{er}"));
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|er| panic!("{er}"))));
                }
            }
        }
        let Some((seat, a)) = ask else { break };
        let answer = bots[usize::from(seat)].choose(&a);
        s.answer(seat, &answer)
            .unwrap_or_else(|er| panic!("{}", er.reason()));
        for &id in &answer.ids {
            let d = dec.expect("the direct engine poses too");
            let p = e.pose(d);
            let i = p.index_of(id).expect("listed in the direct engine");
            dec = decision(e.engine(Some((d.tag, i))));
        }
        answered += 1;
        assert_eq!(s.chain(), e.ring.hash(), "after answer {answered}");
    }
    assert!(answered > 100, "the game ran ({answered} answers)");
}

/// F34: a decision listed again (a tag miss) holds exactly the codes its
/// frame lists, never zero padding up to a larger count.
#[test]
fn a_relisted_decision_has_no_padding() {
    let Some((book, _, setup)) =
        gx_server::real::bench_game(gx_server::real::SEED, false).unwrap_or_else(|e| panic!("{e}"))
    else {
        println!("fx_session: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let (mut e, o) = Direct::new(book, &setup);
    let d = decision(o).expect("a first decision");
    let exact = e.pose(d).codes;
    assert_eq!(exact.len(), usize::from(d.count));
    let mut big = d;
    big.count += 3;
    {
        let mut src = StoreRng;
        let env = Env::new(&mut src, &e.prog, &mut *e.x);
        legal::clear_tag(env.legal_tag);
    }
    let p = e.pose(big);
    assert_eq!(p.codes, exact, "a miss lists what the frame lists");
}
