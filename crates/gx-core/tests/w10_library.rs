//! Search a library, shuffle, put onto the battlefield (w10-library;
//! docs/hld/04-control-stack.md "Decisions"; CR 701.23, 701.24, 400.6,
//! 614.1d, 701.26a, 800.4a): `SEARCH` poses a `LIBRARY` choice over the
//! searcher's cards that pass the filter; the picks (none allowed, since a
//! search for a quality may fail to find, 701.23b) land in set register `s0`;
//! `PUT_ONTO_BATTLEFIELD` enters each tapped without a `Tap`, and `SHUFFLE`
//! runs after the search whatever was found (701.24a). The routines are the
//! ops `gx-compile`'s library shapes emit. Four seats; every engine call runs
//! armed, allocating nothing. Invented card names only.
//!
//! `SCRY` and `SURVEIL` are in `w10_library2.rs`.

gx_alloc::install!();

use gx_view::ce::part::features::Features;
use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_prog::filter::{Clause, Filter, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Timing, Trigger, seat, this};
use gx_state::event::emit::rollback;
use gx_state::event::{EmitStore, Event, EventKind as K, emit, open_mark};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, LAND};

/// "Stub Trail Map": search for up to one land card, put it onto the
/// battlefield tapped, then shuffle.
const TRAIL: u16 = 401;
/// "Stub Twin Search": search for exactly two cards, no quality; put them
/// into your hand.
const TWIN: u16 = 402;
/// "Stub Tap Watcher": "whenever a permanent becomes tapped, ...".
const WATCH: u16 = 403;
/// "Stub Plain Land": a land.
const FIELDC: u16 = 410;
/// Filler: a creature.
const FILLER: u16 = 411;

const TRAIL_R: u16 = 9;
const TWIN_R: u16 = 10;
const WATCH_R: u16 = 12;

/// Constant words: a land in a library at `#0`, any card at `#LAND_WORDS`.
struct Book {
    trail: Vec<Instr>,
    twin: Vec<Instr>,
    ret: Vec<Instr>,
    consts: Vec<u32>,
}

/// A card of `types` in a library.
fn in_library(types: Option<u16>) -> Filter {
    let mut lit = 1u128 << sig::ZONE;
    if let Some(t) = types {
        lit |= u128::from(t) << sig::TYPES;
    }
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

fn ops(text: &str) -> Vec<Instr> {
    let mut ops = vec![Instr::ZERO; 32];
    let n = assemble(text, &mut ops).expect("the routine assembles");
    ops.truncate(n + 1);
    ops
}

impl Book {
    fn new() -> Book {
        let land = in_library(Some(LAND));
        let any = in_library(None);
        let mut consts = vec![0u32; land.words() + any.words()];
        let (l, a) = consts.split_at_mut(land.words());
        land.encode(l);
        any.encode(a);
        Book {
            // max 1, min 0; search; put each tapped at once; shuffle.
            trail: ops("LOAD r0, #1\nSEARCH r0, #0, ctx.controller\nBATCH_OPEN\n\
                 FOR_EACH_IN r1, s0, #6\nPUT_ONTO_BATTLEFIELD r1, ctx.controller, #1\n\
                 NEXT #3\nBATCH_CLOSE\nSHUFFLE ctx.controller\nRET"),
            // max 2, min 2: exactly two, no quality; into the hand.
            twin: ops(&format!(
                "LOAD r0, #514\nSEARCH r0, #{}, ctx.controller\nMOVE_SET s0, #1, #0\nRET",
                land.words()
            )),
            ret: ops("RET"),
            consts,
        }
    }
    fn spell(&self, card: u16) -> Option<Spell<'_>> {
        let (ops, routine) = match card {
            TRAIL => (&self.trail, TRAIL_R),
            TWIN => (&self.twin, TWIN_R),
            _ => return None,
        };
        Some(Spell {
            timing: Timing::Instant,
            ops,
            consts: &self.consts,
            regs: 3 | 1 << 4,
            routine,
            ..Spell::EMPTY
        })
    }
    fn watcher(&self) -> Trigger<'_> {
        Trigger {
            on: On::Tapped,
            seat: seat::ANY,
            this: this::ANY,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.ret,
                regs: 1,
                routine: WATCH_R,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            FIELDC => LAND,
            WATCH => ENCHANTMENT,
            _ => CREATURE,
        };
        Face {
            types,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        Book::spell(self, card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            TRAIL_R => Book::spell(self, TRAIL),
            TWIN_R => Book::spell(self, TWIN),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == WATCH && i == 0).then(|| self.watcher())
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == WATCH_R).then(|| self.watcher())
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(Book::new);

/// The full log: every emitted row, in order.
struct Log(Box<[Event; 16384]>, usize);

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.0.get_mut(self.1) {
            *e = *ev;
        }
        self.1 += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

impl Log {
    fn since(&self, at: usize) -> &[Event] {
        &self.0[at.min(self.1)..self.1.min(self.0.len())]
    }
}

/// Twelve lands and twelve creatures per seat: a library with both after
/// the opening hands.
const DECK: [u16; 24] = [
    FIELDC, FILLER, FIELDC, FILLER, FIELDC, FILLER, FIELDC, FILLER, FIELDC, FILLER, FIELDC, FILLER,
    FIELDC, FILLER, FIELDC, FILLER, FIELDC, FILLER, FIELDC, FILLER, FIELDC, FILLER, FIELDC, FILLER,
];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u16,
}

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log(Box::new([Event::ZERO; 16384]), 0),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        let o = w.step();
        let d = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        (w, decision(d))
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        );
        assert_eq!(armed.disarm(), 0, "apply allocated");
        o.unwrap()
    }

    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    /// The legal list of `d`, in order.
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            (0..u32::from(count))
                .map(|i| legal::nth(cx, f, kind, i).unwrap())
                .collect()
        })
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
    }

    /// A card `card` owned and controlled by `owner`, created in `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// The slots of `seat`'s library, top first.
    fn library(&mut self, seat: u8) -> Vec<u16> {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat))).to_vec()
    }

    /// The land cards of `seat`'s library, by slot.
    fn lands(&mut self, seat: u8) -> Vec<u16> {
        self.library(seat)
            .into_iter()
            .filter(|&s| self.g.slots[usize::from(s)].card == FIELDC)
            .collect()
    }

    fn logged(&self, at: usize, k: K) -> usize {
        self.log
            .since(at)
            .iter()
            .filter(|e| e.event_kind() == Some(k))
            .count()
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn on_battlefield(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].zone == zone::battlefield(n4::N)
    }

    fn tapped(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].status & status::TAPPED != 0
    }
}

/// Puts `card` in every hand and passes `d0` once: the next priority
/// holder's copy and its decision (every spell here is instant speed and
/// costs nothing).
fn held_by_next(w: &mut W, d0: Decision, card: u16) -> (ObjRef, Decision) {
    let mut held = [ObjRef::from_u32(0); 4];
    for s in 0..4u8 {
        held[usize::from(s)] = w.put(card, s, zone::hand(usize::from(s)));
    }
    let d = decision(w.apply(&d0, 0));
    (held[usize::from(d.seat)], d)
}

/// Casts the spell in `slot` from `d`'s list.
fn cast(w: &mut W, d: &Decision, slot: u16) -> Outcome {
    let want =
        |c: u32| class_of(c) == class::CAST && gx_core::control::cast::split(arg_of(c)).0 == slot;
    let (posing, kind, count) = (d.frame, d.kind, d.count);
    let i = w
        .with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count)).find(|&i| legal::nth(cx, f, kind, i).is_some_and(want))
        })
        .expect("the spell is castable");
    w.apply(d, i as u16)
}

/// Passes from `o` to the search's `Choose` decision.
fn to_search(w: &mut W, o: Outcome) -> Decision {
    decision(w.until(o, |w, d| {
        d.kind == DecisionKind::Choose && w.posing(d) == Some(FrameKind::Choose)
    }))
}

/// Passes until the stack is empty at a priority decision.
fn resolve_fully(w: &mut W, o: Outcome) -> Decision {
    decision(w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.stack_len() == 0
    }))
}

/// The slots a `LIBRARY` decision lists as picks, and whether it lists `DONE`.
fn picks(w: &mut W, d: &Decision) -> (Vec<u16>, bool) {
    let list = w.list(d);
    let slots = list
        .iter()
        .filter(|&&c| class_of(c) == class::CHOOSE)
        .map(|&c| arg_of(c) as u16)
        .collect();
    let done = list.iter().any(|&c| class_of(c) == class::DONE);
    (slots, done)
}

/// CR 701.23, 701.24a, 400.6, 614.1d, 701.26a: "Stub Trail Map" searches
/// for up to one land and puts it onto the battlefield tapped, then
/// shuffles. The searcher is offered exactly the lands of its own library
/// (and `DONE`: finding none is allowed, 701.23b); the land it picks enters
/// tapped with no `Tap` event, so a "becomes tapped" watcher does not fire;
/// the library is shuffled once.
#[test]
fn a_search_puts_the_found_land_onto_the_battlefield_tapped_and_shuffles() {
    let (mut w, d0) = W::new(7);
    w.put(WATCH, 2, zone::battlefield(n4::N));
    let (spell, d) = held_by_next(&mut w, d0, TRAIL);
    let me = d.seat;
    let lands = w.lands(me);
    assert!(lands.len() >= 2, "the library holds lands");
    let before = w.library(me).len();
    let at = w.log.1;
    let o = cast(&mut w, &d, spell.slot);
    let q = to_search(&mut w, o);
    assert_eq!(q.seat, me, "the searcher chooses");
    let (offered, done) = picks(&mut w, &q);
    let mut want = lands.clone();
    want.sort_unstable();
    assert_eq!(offered, want, "its own library's lands, by slot");
    assert!(done, "a search for a quality may find nothing (701.23b)");
    // CR 701.23a, 401.2: the searcher looks at every card in its library,
    // including non-matching ones, and no other seat does.
    let lib = w.library(me);
    assert!(
        lib.iter().any(|s| !offered.contains(s)),
        "library also holds non-matching cards"
    );
    for &s in &lib {
        assert_eq!(w.g.slots[usize::from(s)].known, 1 << me, "slot {s}");
    }
    assert_eq!(
        w.logged(at, K::LookAt),
        before,
        "one LookAt row per library card"
    );
    // Pick the first land offered: entry 0.
    let found = offered[0];
    let o = w.apply(&q, 0);
    resolve_fully(&mut w, o);
    assert!(
        w.on_battlefield(found),
        "the found land is on the battlefield"
    );
    assert!(w.tapped(found), "614.1d: it enters tapped");
    assert_eq!(w.logged(at, K::Tap), 0, "entering tapped is no Tap event");
    assert_eq!(w.logged(at, K::TriggerPend), 0, "it never became tapped");
    assert_eq!(w.library(me).len(), before - 1);
    assert_eq!(w.logged(at, K::Shuffle), 1, "the library is shuffled once");
    assert_eq!(w.g.slots[usize::from(found)].owner(), me);
    for s in w.library(me) {
        assert_eq!(
            w.g.slots[usize::from(s)].known,
            0,
            "shuffle clears known on slot {s}"
        );
    }
}

/// CR 701.23b, 701.24a: a seat that finds nothing (it answers `DONE`)
/// still shuffles, and puts nothing onto the battlefield.
#[test]
fn a_search_that_finds_nothing_still_shuffles() {
    let (mut w, d0) = W::new(8);
    let (spell, d) = held_by_next(&mut w, d0, TRAIL);
    let me = d.seat;
    let before = w.library(me);
    let at = w.log.1;
    let o = cast(&mut w, &d, spell.slot);
    let q = to_search(&mut w, o);
    let list = w.list(&q);
    let done = list
        .iter()
        .position(|&c| class_of(c) == class::DONE)
        .expect("DONE is listed");
    let o = w.apply(&q, done as u16);
    resolve_fully(&mut w, o);
    assert_eq!(
        w.logged(at, K::Shuffle),
        1,
        "it shuffled with nothing found"
    );
    assert_eq!(w.library(me).len(), before.len());
    for s in before {
        assert!(!w.on_battlefield(s), "nothing entered");
    }
}

/// CR 701.23d, 101.3: a search for exactly two cards with no quality must
/// pick two while it can: `DONE` is not listed until the second pick, and
/// a card picked is no longer offered. Both go to the hand.
#[test]
fn an_exact_search_with_no_quality_must_pick_two() {
    let (mut w, d0) = W::new(9);
    let (spell, d) = held_by_next(&mut w, d0, TWIN);
    let me = d.seat;
    let lib = w.library(me);
    let hand = |w: &mut W| {
        let r = w.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(me))).len()
    };
    let in_hand = hand(&mut w);
    let o = cast(&mut w, &d, spell.slot);
    let q = to_search(&mut w, o);
    let (offered, done) = picks(&mut w, &q);
    assert_eq!(offered.len(), lib.len(), "every card of the library");
    assert!(!done, "two picks are owed: no DONE yet");
    let first = offered[0];
    let q2 = decision(w.apply(&q, 0));
    assert_eq!(q2.kind, DecisionKind::Choose);
    let (offered2, done2) = picks(&mut w, &q2);
    assert_eq!(offered2.len(), lib.len() - 1, "the picked card is gone");
    assert!(!offered2.contains(&first));
    assert!(!done2, "one more pick is owed");
    let second = offered2[0];
    let o = w.apply(&q2, 0);
    resolve_fully(&mut w, o);
    for s in [first, second] {
        assert_eq!(
            w.g.slots[usize::from(s)].zone,
            zone::hand(usize::from(me)),
            "slot {s} went to the hand"
        );
    }
    // The spell left the hand when cast.
    assert_eq!(hand(&mut w), in_hand - 1 + 2);
}

/// CR 800.4a: the searcher concedes while it chooses. Its spell leaves
/// with it, the frames unwind, and the game goes on with no decision asked
/// of the departed seat and none empty.
#[test]
fn a_concession_while_the_searcher_chooses_leaves_the_game_sound() {
    let (mut w, d0) = W::new(10);
    let (spell, d) = held_by_next(&mut w, d0, TRAIL);
    let me = d.seat;
    let o = cast(&mut w, &d, spell.slot);
    let q = to_search(&mut w, o);
    assert_eq!(q.seat, me);
    let armed = gx_alloc::check::arm();
    let left = w.with(|cx| game::leave(cx, 1 << me));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(left, Ok(true));
    let mut o = w.step();
    assert_eq!(w.stack_len(), 0, "the spell left with its controller");
    for _ in 0..300 {
        let Outcome::Decision(x) = o else { break };
        assert_ne!(x.answerer, me);
        assert!(x.count > 0, "a decision with no action: {x:?}");
        o = w.apply(&x, 0);
    }
}

/// D6, CR 701.24a: the whole resolution rolled back to the mark taken as
/// the search is posed restores the library order, the slots and the
/// frames byte for byte (the pick, the put and the shuffle undone).
#[test]
fn rollback_across_the_resolution_restores_the_library_order() {
    let (mut w, d0) = W::new(11);
    let (spell, d) = held_by_next(&mut w, d0, TRAIL);
    let me = d.seat;
    let o = cast(&mut w, &d, spell.slot);
    let q = to_search(&mut w, o);
    let order = w.library(me);
    let slots = w.g.slots.to_vec();
    let h = open_mark::<Full, dyn FullLog, St>(&mut w.g, &w.log).unwrap();
    let o = w.apply(&q, 0);
    resolve_fully(&mut w, o);
    assert_ne!(w.library(me), order, "the library changed");
    let mut keeps = [Event::ZERO; 8];
    let armed = gx_alloc::check::arm();
    rollback::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut w.log, h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.library(me), order, "the order is back");
    assert_eq!(w.g.slots.to_vec(), slots, "every slot is back");
}

/// The exec of `PUT_ONTO_BATTLEFIELD` alone: a card of the owner's goes
/// onto the battlefield untapped with flag 0 and tapped with flag 1; a card
/// already there, or one of another seat's, is not moved (a stale or foreign
/// put does nothing / is not built).
#[test]
fn put_onto_the_battlefield_by_flag() {
    use gx_core::exec::{Context, Exec, Routine, Work};
    use gx_view::derive::PullCx;
    let (mut w, _) = W::new(13);
    let a = w.put(FIELDC, 1, zone::hand(1));
    let b = w.put(FIELDC, 1, zone::hand(1));
    let code = ops(
        "PUT_ONTO_BATTLEFIELD r0, ctx.controller, #0\nPUT_ONTO_BATTLEFIELD r1, ctx.controller, #1\nRET",
    );
    let routine = Routine {
        ops: &code,
        consts: &[],
    };
    let mut staged = [Event::ZERO; 8];
    let mut payload = [0u16; 8];
    let armed = gx_alloc::check::arm();
    let mut ex = Exec::new(
        Context::seats(1, 1),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&*BOOK, &mut *w.x),
        },
    );
    ex.regs.r[0] = a.to_u32();
    ex.regs.r[1] = b.to_u32();
    let r =
        ex.run::<Full, dyn FullLog, St, _>(&mut w.g, &mut w.d, &mut w.log, &mut StoreRng, &routine, 100);
    assert_eq!(armed.disarm(), 0, "exec allocated");
    r.unwrap();
    assert!(
        w.on_battlefield(a.slot) && !w.tapped(a.slot),
        "flag 0: untapped"
    );
    assert!(
        w.on_battlefield(b.slot) && w.tapped(b.slot),
        "flag 1: tapped"
    );
    // CR 110.2a: another seat's card enters under the named seat (seat 1 here).
    let c = w.put(FIELDC, 2, zone::hand(2));
    let mut ex = Exec::new(
        Context::seats(1, 1),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&*BOOK, &mut *w.x),
        },
    );
    ex.regs.r[0] = c.to_u32();
    let r = ex.run::<Full, dyn FullLog, St, _>(
        &mut w.g,
        &mut w.d,
        &mut w.log,
        &mut StoreRng,
        &Routine {
            ops: &ops("PUT_ONTO_BATTLEFIELD r0, ctx.controller, #0\nRET"),
            consts: &[],
        },
        100,
    );
    r.unwrap();
    assert!(w.on_battlefield(c.slot), "another seat's card enters");
    assert_eq!(w.g.slots[usize::from(c.slot)].controller(), 1);
    assert_eq!(w.g.slots[usize::from(c.slot)].owner(), 2);
}

/// CR 701.23a: searching a library emits `LookAt` only for cards the searching
/// seat does not already know, in zone order, all in one batch.
#[test]
fn search_skips_look_at_for_already_known_cards() {
    let (mut w, d0) = W::new(11);
    let (spell, d) = held_by_next(&mut w, d0, TRAIL);
    let me = d.seat;
    let lib = w.library(me);
    assert!(lib.len() >= 2);
    // Mark the top card as already known by the searcher.
    w.g.slots[usize::from(lib[0])].known |= 1 << me;
    let at = w.log.1;
    let o = cast(&mut w, &d, spell.slot);
    let _q = to_search(&mut w, o);
    let looks: Vec<_> = w.log.0[at..]
        .iter()
        .filter(|e| e.kind == K::LookAt as u8)
        .copied()
        .collect();
    assert_eq!(
        looks.len(),
        lib.len() - 1,
        "already-known card gets no second LookAt row"
    );
    let batch = looks[0].batch;
    for (ev, &slot) in looks.iter().zip(lib[1..].iter()) {
        assert_eq!(ev.batch, batch, "all LookAt rows share one batch");
        assert_eq!(ev.a & 0xFFFF, u32::from(slot), "zone order");
        assert_eq!(ev.b, 1 << me);
    }
    for &s in &lib {
        assert_eq!(w.g.slots[usize::from(s)].known, 1 << me);
    }
}
