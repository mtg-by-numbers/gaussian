//! The roots of the search tests: a real four-seat Commander game played by
//! `Heuristic` at every seat, and the eight positions taken from it.
//!
//! Copied from `tests/fair/roots.rs` (SR3B's builder): Bazel compiles each
//! test's sources on its own, so a test cannot share a file with another. The
//! difference here is that a root keeps its posed decision and legal list,
//! which the search needs and the world test did not.

use gx_bench::real::Missing;
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, commander, frame_at,
    step,
};
use gx_core::legal;
use gx_policy::{Ctx as PolCtx, Heuristic, answer_with_names};
use gx_prog::format::FormatId;
use gx_state::event::EmitStore;
use gx_state::event::emit::frame::NONE_BELOW;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::play::scratch::Scratch;
use gx_view::ce::part::Program;

pub type St = gx_state::play::store::Store;
pub type Dv = gx_state::play::store::Derived;
pub const N: usize = gx_state::play::store::N;

const SEED: u64 = 3;
const TURN_CAP: u32 = 40;
const MAX_DECISIONS: u64 = 200_000;
/// Every this many decisions, a decision with two or more options is a root.
const EVERY: u64 = 50;
/// At most this many roots from play.
const ROOTS: usize = 8;
/// Roots posed while a stack object resolves the test must hold.
const STACK_ROOTS: usize = 2;

/// One root: a position, its posed decision and its legal list.
pub struct Root {
    pub label: String,
    pub g: Box<St>,
    pub d: Box<Dv>,
    pub dec: Decision,
    pub codes: Vec<u32>,
}

/// The card release and the roots.
pub struct Fixture {
    pub cmdr: RealCmdr,
    pub roots: Vec<Root>,
}

impl Fixture {
    /// The program the game plays.
    pub fn program(&self) -> &dyn Program {
        &self.cmdr.book
    }
}

/// Whether the decision's frame chain holds a `Resolve` frame under a `Choose`.
fn choose_in_resolution(g: &mut St, dec: &Decision) -> bool {
    if dec.kind != DecisionKind::Choose {
        return false;
    }
    let r = g.regions();
    let mut at = dec.frame;
    while let Some(f) = frame_at(r.frames, r.control.used, at) {
        if f.kind == FrameKind::Resolve {
            return true;
        }
        if f.below == NONE_BELOW {
            return false;
        }
        at = f.below;
    }
    false
}

/// The decision's legal list into `out`: the posed list when the `Scratch`
/// holds it, else a listing.
fn list_codes(
    x: &mut Scratch,
    g: &mut St,
    d: &mut Dv,
    book: &dyn Program,
    dec: &Decision,
    out: &mut [u32; 1024],
) -> usize {
    if let Some(codes) = legal::posed(&*x, &*g, dec)
        && let Some(dst) = out.get_mut(..codes.len())
    {
        dst.copy_from_slice(codes);
        return codes.len();
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let Some(f) = cx.frame(dec.frame) else {
        return 0;
    };
    let n = usize::from(dec.count).min(out.len());
    let mut sink = legal::Sink::all(&mut out[..n]);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    n
}

/// Plays the game and takes the roots, or `None` when the card release is
/// absent.
pub fn build() -> Option<Fixture> {
    let cmdr = match real_cmdr::load_fixed() {
        Ok(c) => c,
        Err(Missing::Absent) => {
            eprintln!("sim: SKIP: {}", gx_front::ogram::ABSENT);
            return None;
        }
        Err(Missing::Broken(why)) => panic!("sim: card release: {why}"),
    };
    let mut roots: Vec<Root> = Vec::new();
    let mut x = Box::new(Scratch::ZERO);
    {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        g.set_rng(&Xoshiro256::from_seed(SEED));
        let book = &cmdr.book;
        let decks: [&[u16]; N] = core::array::from_fn(|i| cmdr.decks[i].as_slice());
        let cmds: [&[u16]; N] =
            core::array::from_fn(|i| core::slice::from_ref(&cmdr.commanders[i]));
        let first = {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, book, &mut *x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: FormatId::Commander as u8,
            };
            commander::start_with(&mut cx, &setup, &cmds, Options { autopay: true })
                .expect("sim: start");
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, book, &mut *x);
            match step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env) {
                Ok(Outcome::Decision(o)) => o,
                other => panic!("sim: first step: {other:?}"),
            }
        };
        let mut pols = [Heuristic::new(); N];
        let mut ords = [0u32; N];
        let mut code_buf = [0u32; 1024];
        let mut o = Outcome::Decision(first);
        let (mut decisions, mut next, mut next_stack) = (0u64, 0u64, 0u64);
        let (mut periodic, mut stack) = (0usize, 0usize);
        while let Outcome::Decision(dec) = o {
            let turn = EmitStore::regions(&mut *g).turn_plan.turn_no;
            if turn > TURN_CAP
                || decisions >= MAX_DECISIONS
                || roots.len() >= ROOTS
                || (periodic >= ROOTS - STACK_ROOTS && stack >= STACK_ROOTS)
            {
                break;
            }
            let n = list_codes(&mut x, &mut g, &mut d, book, &dec, &mut code_buf);
            let posed = dec.count >= 2 && dec.kind != DecisionKind::Mulligan;
            let inside = posed && choose_in_resolution(&mut g, &dec);
            let by_period = posed && decisions >= next && periodic < ROOTS - STACK_ROOTS;
            let by_stack = inside && stack < STACK_ROOTS && decisions >= next_stack;
            if by_period || by_stack {
                roots.push(Root {
                    label: format!("play@{decisions}{}", if inside { "/resolve" } else { "" }),
                    g: Box::new(*g),
                    d: Box::new(*d),
                    dec,
                    codes: code_buf[..n].to_vec(),
                });
                if by_period {
                    periodic += 1;
                    next = decisions + EVERY;
                }
                if inside {
                    stack += 1;
                    next_stack = decisions + 10;
                }
            }
            let s = usize::from(dec.answerer);
            let cx = PolCtx {
                seed: SEED,
                seat: dec.answerer,
                ordinal: ords[s],
                turn,
            };
            ords[s] = ords[s].saturating_add(1);
            let chars = match gx_view::chars::pull(&*g, &mut *d, book, &mut *x) {
                Ok(_) => Some(gx_view::derive::Buffer::view(&*d)),
                Err(_) => None,
            };
            let ans = answer_with_names(
                &mut pols[s],
                &mut *g,
                chars,
                &dec,
                &code_buf[..n],
                &cx,
                book.choosable_names(),
            );
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, book, &mut *x);
            o = match apply::<NoJournal, (), St, StoreRng>(
                &mut g,
                &mut d,
                &mut (),
                &mut env,
                dec.tag,
                ans,
            ) {
                Ok(o) => o,
                Err(e) => panic!("sim: apply: {e:?}"),
            };
            decisions += 1;
        }
    }
    assert!(
        !roots.is_empty(),
        "the game posed no decision with two or more options"
    );
    Some(Fixture { cmdr, roots })
}

/// Whether two stores hold the same live bytes.
pub fn same_store(a: &St, b: &St) -> bool {
    gx_state::play::fork::live_eq(a, b)
}
