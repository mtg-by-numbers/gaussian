//! The roots of the tree tests: a real four-seat Commander game played by
//! `Heuristic` at every seat, the eight positions `tests/sim/roots.rs` takes
//! from it, plus the first decision of the first attack declaration with two
//! or more options and the first `Topic::Target` decision with two or more.
//!
//! A root is a *searched* point, so a position whose only actions are a pass
//! and priority mana abilities is not one (the tree never searches a mana
//! ability, D1 (b)). The game poses such a position, and it is kept as
//! [`Fixture::mana`] for the test that holds the filter.
//!
//! Copied from `tests/sim/roots.rs` (SR1B's builder): Bazel compiles each
//! test's sources on its own, so a test cannot share a file with another.

use gx_bench::real::Missing;
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, Topic, apply, commander,
    frame_at, step,
};
use gx_core::legal::{self, class, class_of};
use gx_policy::{Ctx as PolCtx, Heuristic, answer_with_names};
use gx_prog::format::FormatId;
use gx_state::event::EmitStore;
use gx_state::event::emit::frame::NONE_BELOW;
use gx_state::journal::NoJournal;
use gx_state::play::scratch::Scratch;
use gx_state::rng::Xoshiro256;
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
    /// The first decision of an attack declaration.
    pub attack: Root,
    /// A `Topic::Target` decision.
    pub target: Root,
    /// A priority decision whose list holds a pass and mana abilities and
    /// nothing else: not a searched point (D1 (b)), so it is not in
    /// [`Fixture::all`].
    pub mana: Root,
}

impl Fixture {
    /// The program the game plays.
    pub fn program(&self) -> &dyn Program {
        &self.cmdr.book
    }

    /// Every root: the eight from play, the attack root, the target root.
    pub fn all(&self) -> impl Iterator<Item = &Root> {
        self.roots.iter().chain([&self.attack, &self.target])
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
pub fn list_codes(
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
            eprintln!("tree: SKIP: {}", gx_front::ogram::ABSENT);
            return None;
        }
        Err(Missing::Broken(why)) => panic!("tree: card release: {why}"),
    };
    let mut roots: Vec<Root> = Vec::new();
    let mut attack: Option<Root> = None;
    let mut target: Option<Root> = None;
    let mut mana: Option<Root> = None;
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
                .expect("tree: start");
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, book, &mut *x);
            match step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env) {
                Ok(Outcome::Decision(o)) => o,
                other => panic!("tree: first step: {other:?}"),
            }
        };
        let mut pols = [Heuristic::new(); N];
        let mut ords = [0u32; N];
        let mut code_buf = [0u32; 1024];
        let mut o = Outcome::Decision(first);
        let (mut decisions, mut next, mut next_stack) = (0u64, 0u64, 0u64);
        let (mut periodic, mut stack) = (0usize, 0usize);
        let mut prev: Option<(DecisionKind, u8, u16)> = None;
        while let Outcome::Decision(dec) = o {
            let turn = EmitStore::regions(&mut *g).turn_plan.turn_no;
            let full =
                roots.len() >= ROOTS || (periodic >= ROOTS - STACK_ROOTS && stack >= STACK_ROOTS);
            if turn > TURN_CAP
                || decisions >= MAX_DECISIONS
                || (full && attack.is_some() && target.is_some() && mana.is_some())
            {
                break;
            }
            let n = list_codes(&mut x, &mut g, &mut d, book, &dec, &mut code_buf);
            let list = &code_buf[..n];
            if mana.is_none() && dec.kind == DecisionKind::Priority {
                let has = |k: u8| list.iter().any(|&c| class_of(c) == k);
                let mana_only = list
                    .iter()
                    .all(|&c| matches!(class_of(c), class::PASS | class::MANA));
                if has(class::MANA) && mana_only {
                    mana = Some(take(&g, &d, dec, list, format!("mana@{decisions}")));
                }
            }
            let first_attack = dec.kind == DecisionKind::DeclareAttackers
                && dec.count >= 2
                && prev != Some((dec.kind, dec.answerer, dec.frame));
            if first_attack && attack.is_none() {
                attack = Some(take(&g, &d, dec, list, format!("attack@{decisions}")));
            }
            if dec.kind == DecisionKind::Choose
                && dec.topic == Topic::Target
                && dec.count >= 2
                && target.is_none()
            {
                target = Some(take(&g, &d, dec, list, format!("target@{decisions}")));
            }
            prev = Some((dec.kind, dec.answerer, dec.frame));
            // A searched root holds two or more actions the tree may search; a
            // pass beside mana abilities alone holds one (D1 (b)).
            let posed = dec.count >= 2
                && dec.kind != DecisionKind::Mulligan
                && list.iter().filter(|&&c| class_of(c) != class::MANA).count() >= 2;
            let inside = posed && choose_in_resolution(&mut g, &dec);
            let by_period = posed && decisions >= next && periodic < ROOTS - STACK_ROOTS;
            let by_stack = inside && stack < STACK_ROOTS && decisions >= next_stack;
            if (by_period || by_stack) && !full {
                roots.push(Root {
                    label: format!("play@{decisions}{}", if inside { "/resolve" } else { "" }),
                    g: Box::new(*g),
                    d: Box::new(*d),
                    dec,
                    codes: list.to_vec(),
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
                list,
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
                Err(e) => panic!("tree: apply: {e:?}"),
            };
            decisions += 1;
        }
    }
    assert!(
        !roots.is_empty(),
        "the game posed no decision with two or more options"
    );
    Some(Fixture {
        cmdr,
        roots,
        attack: attack.expect("the game posed no attack declaration with two options"),
        target: target.expect("the game posed no target decision with two options"),
        mana: mana.expect("the game posed no priority decision with a mana ability"),
    })
}

/// A root at `dec` of the position `(g, d)`.
fn take(g: &St, d: &Dv, dec: Decision, codes: &[u32], label: String) -> Root {
    Root {
        label,
        g: Box::new(*g),
        d: Box::new(*d),
        dec,
        codes: codes.to_vec(),
    }
}

/// Whether two stores hold the same live bytes.
pub fn same_store(a: &St, b: &St) -> bool {
    gx_state::play::fork::live_eq(a, b)
}
