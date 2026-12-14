//! The roots of the fairness test: a real four-seat Commander game played by
//! `Heuristic` at every seat, and roots edited from it through `emit`.

use gx_bench::real::Missing;
use gx_bench::real_cmdr::{self, RealCmdr, link};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, commander, frame_at,
    step,
};
use gx_core::legal;
use gx_policy::{Ctx as PolCtx, Heuristic, answer_with_names};
use gx_prog::format::FormatId;
use gx_state::event::emit::frame::NONE_BELOW;
use gx_state::event::{EmitStore, Event, EventKind, emit, open_mark};
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos};
use gx_view::ce::part::Program;

pub type St = gx_state::store::n4::Store;
pub type Dv = gx_state::store::n4::Derived;
pub const N: usize = gx_state::store::n4::N;

const SEED: u64 = 3;
const TURN_CAP: u32 = 40;
const MAX_DECISIONS: u64 = 200_000;
/// Every this many decisions, a decision with two or more options is a root.
const EVERY: u64 = 50;
/// At most this many roots from play.
const ROOTS: usize = 8;
/// Roots posed while a stack object resolves the test must hold.
pub const STACK_ROOTS: usize = 2;

/// One root: a position and what it is.
pub struct Root {
    pub label: String,
    pub g: Box<St>,
    pub d: Box<Dv>,
    /// Posed as a `Choose` frame inside a resolution.
    pub in_resolution: bool,
}

/// The card release, the roots and a work buffer for pulling views.
pub struct Fixture {
    pub cmdr: RealCmdr,
    pub roots: Vec<Root>,
    pub x: Box<Scratch>,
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

/// Plays the game and takes the roots, or `None` when the card release is absent.
pub fn build() -> Option<Fixture> {
    let cmdr = match real_cmdr::load_fixed() {
        Ok(c) => c,
        Err(Missing::Absent) => {
            eprintln!("fair: SKIP: {}", gx_front::ogram::ABSENT);
            return None;
        }
        Err(Missing::Broken(why)) => panic!("fair: card release: {why}"),
    };
    Some(build_with(cmdr))
}

/// Cards whose own ability sets their size (CR 604.3), by Oracle id.
const SIZED: [&str; 3] = [
    "27d98b94-a8a1-442b-8940-4ffab51b5164",
    "2876e74f-a242-4995-9702-0b737a1ab67a",
    "32083c9f-04c6-4b6f-9e24-cc8f3cae3e3e",
];

/// [`build`] with the cards of [`SIZED`] in every deck, in place of its first
/// three.
pub fn build_sized() -> Option<Fixture> {
    let mut cmdr = match real_cmdr::load_fixed() {
        Ok(c) => c,
        Err(Missing::Absent) => return None,
        Err(Missing::Broken(why)) => panic!("fair: card release: {why}"),
    };
    let mut lists = cmdr.lists();
    for l in &mut lists {
        for (line, id) in l.main.iter_mut().zip(SIZED) {
            line.0 = id.to_owned();
        }
    }
    let pool = link::Pool::load().expect("fair: the card pool");
    let made = link::link(&pool, &lists).expect("fair: the sized decks link");
    cmdr.decks = core::array::from_fn(|k| made.decks[k].clone());
    cmdr.commanders = core::array::from_fn(|k| made.commanders[k][0]);
    cmdr.book = made.book;
    Some(build_with(cmdr))
}

fn build_with(cmdr: RealCmdr) -> Fixture {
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
                .expect("fair: start");
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, book, &mut *x);
            match step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env) {
                Ok(Outcome::Decision(o)) => o,
                other => panic!("fair: first step: {other:?}"),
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
                    in_resolution: inside,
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
                Err(e) => panic!("fair: apply: {e:?}"),
            };
            decisions += 1;
        }
    }
    assert!(
        !roots.is_empty(),
        "the game posed no decision with two or more options"
    );
    Fixture { cmdr, roots, x }
}

/// Plays up to `max` decisions of (`g`, `d`) with `Heuristic` at every seat
/// and returns the answers; stops early when the game ends. The first step
/// poses the root's own decision again. Returns the answers and the seat of
/// the first decision.
pub fn play<P: Program>(
    book: &P,
    x: &mut Scratch,
    g: &mut St,
    d: &mut Dv,
    max: usize,
) -> (Vec<u16>, Option<u8>) {
    let mut pols = [Heuristic::new(); N];
    let mut ords = [0u32; N];
    let mut codes = [0u32; 1024];
    let (mut answers, mut first) = (Vec::new(), None);
    for _ in 0..max {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        let Ok(Outcome::Decision(dec)) =
            step::<NoJournal, (), St, StoreRng>(g, d, &mut (), &mut env)
        else {
            break;
        };
        first.get_or_insert(dec.answerer);
        let n = list_codes(x, g, d, book, &dec, &mut codes);
        let s = usize::from(dec.answerer);
        let turn = EmitStore::regions(&mut *g).turn_plan.turn_no;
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
            &codes[..n],
            &cx,
            book.choosable_names(),
        );
        answers.push(ans);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        if apply::<NoJournal, (), St, StoreRng>(g, d, &mut (), &mut env, dec.tag, ans).is_err() {
            break;
        }
    }
    (answers, first)
}

fn obj(g: &St, slot: u16) -> u32 {
    g.obj(slot).map_or(0, ObjRef::to_u32)
}

fn emit_one(g: &mut St, d: &mut Dv, ev: &Event) -> bool {
    emit::<NoJournal, (), St>(g, d, &mut (), ev, &[]).is_ok()
}

/// The slot owned by `seat` whose commander marker is set, if any.
fn commander_of(g: &St, seat: usize) -> Option<u16> {
    (0..gx_state::store::n4::S as u16).find(|&s| {
        let x = &g.slots[usize::from(s)];
        x.zone != zone::NONE && usize::from(x.owner()) == seat && x.cmdr & 3 != 0
    })
}

/// Copies of `src` edited through `emit`: a face-down creature, a seen library
/// top, a revealed hand card, one commander in each zone, a link owned by a
/// hidden object, and two roots holding an open undo mark. An edit the root
/// cannot take is named on stderr and skipped.
pub fn edited(src: &[Root]) -> Vec<Root> {
    let mut out = Vec::new();
    let mut add = |label: &str, base: &Root, f: &dyn Fn(&mut St, &mut Dv) -> bool| {
        let (mut g, mut d) = (base.g.clone(), base.d.clone());
        if f(&mut g, &mut d) {
            out.push(Root {
                label: label.to_string(),
                g,
                d,
                in_resolution: base.in_resolution,
            });
            true
        } else {
            false
        }
    };
    let bf = zone::battlefield(N);
    // Each edit tries the roots newest first: the later the root the fuller the board.
    let each = |f: &mut dyn FnMut(&Root) -> bool| {
        for r in src.iter().rev() {
            if f(r) {
                return;
            }
        }
        eprintln!("fair: no root takes this edit; skipped");
    };
    each(&mut |r| {
        add("face-down", r, &|g, d| {
            let tops: Vec<u16> = g.zone_slots(bf).to_vec();
            tops.iter().any(|&s| {
                emit_one(
                    g,
                    d,
                    &Event::new(EventKind::TurnFaceDown, 1).with_a(obj(g, s)),
                )
            })
        })
    });
    each(&mut |r| {
        add("look-at top", r, &|g, d| {
            let Some(&s) = g.zone_slots(zone::library(1)).first() else {
                return false;
            };
            emit_one(
                g,
                d,
                &Event::new(EventKind::LookAt, 1).with_a(obj(g, s)).with_b(1),
            )
        })
    });
    each(&mut |r| {
        add("revealed hand card", r, &|g, d| {
            let Some(&s) = g.zone_slots(zone::hand(2)).first() else {
                return false;
            };
            emit_one(
                g,
                d,
                &Event::new(EventKind::Reveal, 1)
                    .with_a(obj(g, s))
                    .with_b(0b1111),
            )
        })
    });
    let zones: [(&str, u8); 5] = [
        ("hand", zone::hand(1)),
        ("library", zone::library(1)),
        ("graveyard", zone::graveyard(1)),
        ("exile", zone::exile(N)),
        ("command", zone::command(N)),
    ];
    for (name, z) in zones {
        each(&mut |r| {
            add(&format!("commander in {name}"), r, &|g, d| {
                let Some(c) = commander_of(g, 1) else {
                    return false;
                };
                let ev =
                    Event::zone_move(1, obj(g, c), zone::pack_dest(z, Pos::Top), Cause::Effect);
                g.slots[usize::from(c)].zone == z || emit_one(g, d, &ev)
            })
        });
    }
    each(&mut |r| {
        add("link on a hidden object", r, &|g, d| {
            let Some(&s) = g.zone_slots(zone::hand(1)).first() else {
                return false;
            };
            let value = u32::from(g.slots[usize::from(s)].card) & 0xFFFF;
            let ev = Event::new(EventKind::LinkSet, 1)
                .with_a(obj(g, s))
                .with_b(5 | value << 16);
            emit_one(g, d, &ev)
        })
    });
    // An open undo mark that holds a hidden card's identity (a move out of a
    // hand into a library saves the whole slot) and one that holds none.
    each(&mut |r| {
        add("open mark, hidden bytes", r, &|g, d| {
            let Some(&s) = g.zone_slots(zone::hand(1)).first() else {
                return false;
            };
            let dest = zone::pack_dest(zone::library(1), Pos::Top);
            let ev = Event::zone_move(1, obj(g, s), dest, Cause::Effect);
            open_mark::<Undo, (), St>(g, &()).is_ok()
                && emit::<Undo, (), St>(g, d, &mut (), &ev, &[]).is_ok()
        })
    });
    each(&mut |r| {
        add("open mark, public bytes", r, &|g, d| {
            let Some(&s) = g.zone_slots(bf).first() else {
                return false;
            };
            open_mark::<Undo, (), St>(g, &()).is_ok()
                && emit::<Undo, (), St>(g, d, &mut (), &Event::tap(1, obj(g, s)), &[]).is_ok()
        })
    });
    out
}
