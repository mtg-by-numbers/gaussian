//! A state copied into a store buffer from another game misses the
//! `Scratch` legal list's tag (04 "Flow"; audit W5-3): `legal::posed` never
//! lends one game's list to another, and `apply` never takes its code. The
//! tag's store key folds the header's generator state into the address.
//! Skips, saying so, when the card release is absent.
gx_alloc::install!();

use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, Sink};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;

type St = n4::Store;
type Dv = n4::Derived;

struct Bufs {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

fn enumerate(b: &mut Bufs, book: &gx_bench::real::RealBook, dec: &Decision) -> Vec<u32> {
    let mut x2 = Box::new(Scratch::ZERO);
    let mut buf = vec![0u32; usize::from(dec.count)];
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, &mut *x2);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut b.g, &mut b.d, &mut log, &mut env);
    let f = cx.frame(dec.frame).unwrap_or_else(|| panic!("no frame"));
    let mut sink = Sink::all(&mut buf);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    buf
}

fn to_decision(b: &mut Bufs, r: &gx_bench::real::Real, seed: u64) -> Decision {
    *b.g = St::EMPTY;
    *b.d = Dv::ZERO;
    b.g.set_rng(&Xoshiro256::from_seed(seed));
    let decks: Vec<&[u16]> = r.decks.iter().map(Vec::as_slice).collect();
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &r.book, &mut *b.x);
    let mut log = ();
    {
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut b.g, &mut b.d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start_with(&mut cx, &setup, Options::DEFAULT).unwrap_or_else(|e| panic!("{e:?}"));
    }
    let mut o = step::<NoJournal, (), St, StoreRng>(&mut b.g, &mut b.d, &mut log, &mut env)
        .unwrap_or_else(|e| panic!("{e:?}"));
    loop {
        match o {
            Outcome::Decision(d) if d.kind == DecisionKind::Priority && d.count >= 2 => return d,
            Outcome::Decision(d) => {
                o = apply::<NoJournal, (), St, StoreRng>(
                    &mut b.g, &mut b.d, &mut log, &mut env, d.tag, 0,
                )
                .unwrap_or_else(|e| panic!("{e:?}"));
            }
            other => panic!("{other:?}"),
        }
    }
}

type Snap = (u64, Decision, Box<St>, Box<Dv>, Vec<u32>);

/// Two games at decisions with equal tag, frame, seat, kind and count but
/// different lists: B is posed in the buffer, A's state copied over it; the
/// list `posed` lends for A must be A's or none.
#[test]
fn a_copied_in_state_never_reads_another_games_list() {
    let r = match gx_bench::real::load() {
        Ok(r) => r,
        Err(gx_bench::real::Missing::Absent) => {
            println!("legal_alias: SKIP: {}", gx_front::ogram::ABSENT);
            return;
        }
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    };
    let mut b = Bufs {
        g: Box::new(St::EMPTY),
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
    };
    let mut snaps: Vec<Snap> = Vec::new();
    for seed in 1..=40u64 {
        let d = to_decision(&mut b, &r, seed);
        let list = enumerate(&mut b, &r.book, &d);
        let (mut g, mut dv) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        *g = *b.g;
        *dv = *b.d;
        snaps.push((seed, d, g, dv, list));
    }
    let key = |s: &Snap| (s.1.tag, s.1.frame, s.1.seat, s.1.kind, s.1.count);
    let mut pair = None;
    for (i, a) in snaps.iter().enumerate() {
        if let Some(j) = snaps.iter().position(|c| key(c) == key(a) && c.4 != a.4) {
            pair = Some((i, j));
            break;
        }
    }
    let (i, j) = pair.unwrap_or_else(|| panic!("no two games share a decision identity"));
    let db = to_decision(&mut b, &r, snaps[j].0);
    assert_eq!(db, snaps[j].1);
    *b.g = *snaps[i].2;
    *b.d = *snaps[i].3;
    let da = snaps[i].1;
    let lent = legal::posed(&*b.x, &*b.g, &da).map(<[u32]>::to_vec);
    assert_eq!(lent, None, "another game's list was lent");
    let truth = enumerate(&mut b, &r.book, &da);
    assert_eq!(truth, snaps[i].4);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &r.book, &mut *b.x);
    let mut log = ();
    let res =
        apply::<NoJournal, (), St, StoreRng>(&mut b.g, &mut b.d, &mut log, &mut env, da.tag, 1);
    assert!(res.is_ok(), "a listed option was refused: {res:?}");
}
