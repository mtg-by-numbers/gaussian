//! Look at the top N, take one, the rest on the bottom in a random order
//! (CR 701.20e, 701.20a, 401.4): the ops `gx-compile`'s `Library::LookTake`
//! emits (`routine::library::look`), run on a library shorter than N. The
//! look takes what is there: one `LookAt` per card it holds, the choice
//! offers only its matching cards, and the rest go to the bottom through one
//! `Chance` per position but the last and one `LibraryRandomBottom` row, never a
//! zone change or a shuffle. An empty library looks at nothing and asks
//! nothing. Four seats; every engine call runs armed, allocating nothing.
//! Invented card names only.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_prog::filter::{Clause, Filter, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

/// "Stub Relic Glance": look at the top six, you may reveal an artifact card
/// from among them and put it into your hand, the rest on the bottom in a
/// random order.
const GLANCE: u16 = 421;
/// "Stub Brass Idol": an artifact.
const IDOL: u16 = 422;
/// Filler: a creature.
const FILLER: u16 = 423;
/// "Stub Grand Shuffle": puts up to 400 cards from seat 0 and seat 1's
/// libraries onto their bottoms in a random order (multi-seat, >255 cards).
const BIG_BOTTOM: u16 = 424;

const GLANCE_R: u16 = 21;
const BIG_BOTTOM_R: u16 = 22;

/// The ops `gx-compile` emits for the look (`tests/look_take.rs` there).
const LOOK: &str = "TAKE_TOP s1, ctx.controller, #6\nBATCH_OPEN\nFOR_EACH_IN r0, s1, #5\n\
    LOOK_AT r0, ctx.controller\nNEXT #2\nBATCH_CLOSE\nLOAD r1, #32769\n\
    SEARCH r1, #0, ctx.controller\nSET_OP s1, s0, #3\nBATCH_OPEN\nFOR_EACH_IN r0, s0, #13\n\
    REVEAL r0, #255\nNEXT #10\nBATCH_CLOSE\nMOVE_SET s0, #1, #0\nMOVE_SET s1, #1024, #0\nRET";

/// Collects up to 400 cards from seat 0 and seat 1's libraries and puts them
/// on the bottom of their libraries in a random order.
const BIG_BOTTOM_OPS: &str = "LOAD r0, #0\nTAKE_TOP s0, r0, #400\n\
    LOAD r1, #1\nTAKE_TOP s1, r1, #400\nSET_OP s0, s1, #2\nMOVE_SET s0, #1024, #0\nRET";

struct Book {
    look: Vec<Instr>,
    big_bottom: Vec<Instr>,
    consts: Vec<u32>,
}

/// An artifact card in a library.
fn artifact_in_library() -> Filter {
    let lit = 1u128 << sig::ZONE | u128::from(ARTIFACT) << sig::TYPES;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

impl Book {
    fn new() -> Book {
        let f = artifact_in_library();
        let mut consts = vec![0u32; f.words()];
        f.encode(&mut consts);
        let mut look = vec![Instr::ZERO; 32];
        let n = assemble(LOOK, &mut look).expect("the routine assembles");
        look.truncate(n + 1);
        let mut big_bottom = vec![Instr::ZERO; 32];
        let nb = assemble(BIG_BOTTOM_OPS, &mut big_bottom).expect("big_bottom assembles");
        big_bottom.truncate(nb + 1);
        Book {
            look,
            big_bottom,
            consts,
        }
    }
    fn glance(&self) -> Spell<'_> {
        Spell {
            timing: Timing::Instant,
            ops: &self.look,
            consts: &self.consts,
            regs: 2 | 2 << 4,
            routine: GLANCE_R,
            ..Spell::EMPTY
        }
    }
    fn big_bottom(&self) -> Spell<'_> {
        Spell {
            timing: Timing::Instant,
            ops: &self.big_bottom,
            consts: &self.consts,
            regs: 2 | 2 << 4,
            routine: BIG_BOTTOM_R,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: if card == IDOL { ARTIFACT } else { CREATURE },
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
        match card {
            GLANCE => Some(self.glance()),
            BIG_BOTTOM => Some(self.big_bottom()),
            _ => None,
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            GLANCE_R => Some(self.glance()),
            BIG_BOTTOM_R => Some(self.big_bottom()),
            _ => None,
        }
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

const DECK: [u16; 24] = [FILLER; 24];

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

    /// A card `card` owned and controlled by `owner`, created at the bottom of `z`.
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

    /// Exiles every card of `seat`'s library, then puts `cards` into it,
    /// top first.
    fn set_library(&mut self, seat: u8, cards: &[u16]) -> Vec<u16> {
        for s in self.library(seat) {
            let inc = self.g.slots[usize::from(s)].incarnation;
            let o = ObjRef {
                slot: s,
                incarnation: inc,
            };
            let to = pack_dest(zone::exile(n4::N), Pos::Top);
            self.em(Event::zone_move(0, o.to_u32(), to, Cause::Effect));
        }
        let lib = zone::library(usize::from(seat));
        cards.iter().map(|&c| self.put(c, seat, lib).slot).collect()
    }

    fn logged(&self, at: usize, k: K) -> usize {
        self.log.0[at.min(self.log.1)..self.log.1.min(self.log.0.len())]
            .iter()
            .filter(|e| e.event_kind() == Some(k))
            .count()
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }
}

/// Puts the look in every hand and `library` as every library, passes `d0`
/// once and casts the next priority holder's look: its seat, its library's
/// slots and the outcome.
fn cast_look(w: &mut W, d0: Decision, library: &[u16]) -> (u8, Vec<u16>, Outcome) {
    let mut held = Vec::new();
    let mut libs = Vec::new();
    for s in 0..4u8 {
        held.push(w.put(GLANCE, s, zone::hand(usize::from(s))));
        libs.push(w.set_library(s, library));
    }
    let d = &decision(w.apply(&d0, 0));
    let me = d.seat;
    let (spell, slots) = (held[usize::from(me)], libs[usize::from(me)].clone());
    let want = |c: u32| {
        class_of(c) == class::CAST && gx_core::control::cast::split(arg_of(c)).0 == spell.slot
    };
    let (posing, kind, count) = (d.frame, d.kind, d.count);
    let i = w
        .with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count)).find(|&i| legal::nth(cx, f, kind, i).is_some_and(want))
        })
        .expect("the look is castable");
    let o = w.apply(d, i as u16);
    (me, slots, o)
}

/// Passes until the look's `Choose`, or the empty stack at priority.
fn to_choice_or_end(w: &mut W, o: Outcome) -> Decision {
    decision(w.until(o, |w, d| {
        (d.kind == DecisionKind::Choose && w.posing(d) == Some(FrameKind::Choose))
            || (d.kind == DecisionKind::Priority && w.stack_len() == 0)
    }))
}

/// CR 701.20e, 401.4, 401.7: a look at the top six of a three-card library
/// looks at the three, offers its artifact (and `DONE`: taking is a "may"),
/// and puts the two others on the bottom in a drawn order, the same cards.
#[test]
fn a_library_with_fewer_than_n_cards_takes_what_is_there() {
    let (mut w, d0) = W::new(11);
    let at = w.log.1;
    let (me, slots, o) = cast_look(&mut w, d0, &[FILLER, IDOL, FILLER]);
    let idol = slots[1];
    let q = to_choice_or_end(&mut w, o);
    assert_eq!(q.kind, DecisionKind::Choose, "the look poses its choice");
    assert_eq!(q.seat, me, "the looking seat chooses");
    let list = w.list(&q);
    let offered: Vec<u16> = list
        .iter()
        .filter(|&&c| class_of(c) == class::CHOOSE)
        .map(|&c| arg_of(c) as u16)
        .collect();
    assert_eq!(offered, vec![idol], "only the artifact among the three");
    assert!(list.iter().any(|&c| class_of(c) == class::DONE));
    assert_eq!(w.logged(at, K::LookAt), 3, "one LookAt per card there");
    for &s in &slots {
        assert_eq!(w.g.slots[usize::from(s)].known, 1 << me, "only {me} looked");
    }
    let before_incs = [
        w.g.slots[usize::from(slots[0])].incarnation,
        w.g.slots[usize::from(slots[2])].incarnation,
    ];
    let pick = list
        .iter()
        .position(|&c| class_of(c) == class::CHOOSE)
        .expect("a pick");
    let o = w.apply(&q, pick as u16);
    let end = to_choice_or_end(&mut w, o);
    assert_eq!(end.kind, DecisionKind::Priority);
    assert_eq!(
        w.g.slots[usize::from(idol)].zone,
        zone::hand(usize::from(me)),
        "the artifact is in the hand"
    );
    let mut rest = w.library(me);
    rest.sort_unstable();
    assert_eq!(rest, vec![slots[0], slots[2]], "the two others stay");
    for (s, prev_inc) in [slots[0], slots[2]].into_iter().zip(before_incs) {
        let sl = &w.g.slots[usize::from(s)];
        assert_eq!(sl.known, 0, "remaining card is no longer known");
        assert_eq!(sl.status & status::REVEALED, 0, "REVEALED cleared");
        assert_eq!(sl.incarnation, zone::next_incarnation(prev_inc));
    }
    assert_eq!(w.logged(at, K::Chance), 1, "one draw orders two cards");
    assert_eq!(w.logged(at, K::LibraryRandomBottom), 1);
    assert_eq!(w.logged(at, K::LibraryOrder), 0);
    assert_eq!(w.logged(at, K::Shuffle), 0, "a random order is no shuffle");
    assert_eq!(w.logged(at, K::Reveal), 1, "the taken card is revealed");
}

/// A look at an empty library looks at nothing and asks nothing.
#[test]
fn a_look_at_an_empty_library_does_nothing() {
    let (mut w, d0) = W::new(12);
    let at = w.log.1;
    let (_, _, o) = cast_look(&mut w, d0, &[]);
    let end = to_choice_or_end(&mut w, o);
    assert_eq!(end.kind, DecisionKind::Priority, "no choice is posed");
    for k in [
        K::LookAt,
        K::Chance,
        K::LibraryOrder,
        K::LibraryRandomBottom,
        K::Reveal,
    ] {
        assert_eq!(w.logged(at, k), 0, "{k:?}");
    }
}

/// CR 401.4, 401.5, 400.7 (#1374 item 7): putting looked-at or revealed cards
/// on the bottom of a library in a random order clears `known` and
/// `status::REVEALED` and advances `incarnation` for each placed card.
#[test]
fn random_bottom_clears_known_revealed_and_bumps_incarnation() {
    let (mut w, d0) = W::new(13);
    let mut held = Vec::new();
    let mut libs = Vec::new();
    for s in 0..4u8 {
        held.push(w.put(GLANCE, s, zone::hand(usize::from(s))));
        libs.push(w.set_library(s, &[FILLER, FILLER, FILLER]));
    }
    let d = decision(w.apply(&d0, 0));
    let me = d.seat;
    let spell = held[usize::from(me)];
    let slots = libs[usize::from(me)].clone();
    // Pre-reveal slot 0 to all players and mark `status::REVEALED` so both
    // `known` and `status::REVEALED` are set before random-bottom runs; slots
    // 1..3 will be looked at by `GLANCE`'s `LookAt`.
    let o0 = w.g.obj(slots[0]).unwrap().to_u32();
    w.em(Event::new(K::Reveal, 0).with_a(o0).with_b(0b1111));
    w.g.slots[usize::from(slots[0])].status |= status::REVEALED;
    assert_eq!(w.g.slots[usize::from(slots[0])].known, 0b1111);
    assert_ne!(
        w.g.slots[usize::from(slots[0])].status & status::REVEALED,
        0
    );
    let before_incs: Vec<u16> = slots
        .iter()
        .map(|&s| w.g.slots[usize::from(s)].incarnation)
        .collect();

    let want = |c: u32| {
        class_of(c) == class::CAST && gx_core::control::cast::split(arg_of(c)).0 == spell.slot
    };
    let (posing, kind, count) = (d.frame, d.kind, d.count);
    let i = w
        .with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count)).find(|&i| legal::nth(cx, f, kind, i).is_some_and(want))
        })
        .expect("castable");
    let o = w.apply(&d, i as u16);
    let end = to_choice_or_end(&mut w, o);
    assert_eq!(end.kind, DecisionKind::Priority);
    for (&s, &prev_inc) in slots.iter().zip(&before_incs) {
        let sl = &w.g.slots[usize::from(s)];
        assert_eq!(sl.known, 0, "slot {s} must no longer be known");
        assert_eq!(
            sl.status & status::REVEALED,
            0,
            "slot {s} must clear status::REVEALED"
        );
        assert_eq!(
            sl.incarnation,
            zone::next_incarnation(prev_inc),
            "slot {s} must advance incarnation"
        );
    }
}

/// CR 401.4 (#1374 item 8): random-bottom handles >255 cards in a library
/// (up to `MAX_SHUFFLE`) and multi-seat batches that trigger mid-loop `flush()`
/// without stalling or leaking payload offsets.
#[test]
fn random_bottom_handles_more_than_255_cards_and_mid_loop_flush() {
    let (mut w, d0) = W::new(14);
    w.next = 100;
    let mut held = Vec::new();
    for s in 0..4u8 {
        held.push(w.put(BIG_BOTTOM, s, zone::hand(usize::from(s))));
    }
    // 325 cards in seat 0 (> 255 AND >= staged.len() - 2 = 318 to force a
    // mid-loop flush) plus 180 cards in seat 1 (multi-seat entry after seat 0).
    let s0_cards = vec![FILLER; 325];
    let s1_cards = vec![FILLER; 180];
    let s0_slots = w.set_library(0, &s0_cards);
    let s1_slots = w.set_library(1, &s1_cards);
    let d = decision(w.apply(&d0, 0));
    let me = d.seat;
    let spell = held[usize::from(me)];
    let at = w.log.1;
    let want = |c: u32| {
        class_of(c) == class::CAST && gx_core::control::cast::split(arg_of(c)).0 == spell.slot
    };
    let (posing, kind, count) = (d.frame, d.kind, d.count);
    let i = w
        .with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count)).find(|&i| legal::nth(cx, f, kind, i).is_some_and(want))
        })
        .expect("castable");
    let o = w.apply(&d, i as u16);
    let end = to_choice_or_end(&mut w, o);
    assert_eq!(end.kind, DecisionKind::Priority);
    let mut got0 = w.library(0);
    let mut want0 = s0_slots;
    got0.sort_unstable();
    want0.sort_unstable();
    assert_eq!(got0, want0, "seat 0 keeps all 325 cards");
    let mut got1 = w.library(1);
    let mut want1 = s1_slots;
    got1.sort_unstable();
    want1.sort_unstable();
    assert_eq!(got1, want1, "seat 1 keeps all 180 cards");
    assert_eq!(
        w.logged(at, K::Chance),
        324 + 179,
        "one Chance draw per card minus one for each seat"
    );
    assert_eq!(w.logged(at, K::LibraryRandomBottom), 2);
    assert_eq!(w.logged(at, K::LibraryOrder), 0);
    // Every `LibraryRandomBottom` row must stage at payload offset 0 (no
    // stranded prefix from a mid-loop or prior-seat flush).
    let rows: Vec<Event> = w.log.0[at.min(w.log.1)..w.log.1.min(w.log.0.len())]
        .iter()
        .copied()
        .filter(|e| e.event_kind() == Some(K::LibraryRandomBottom))
        .collect();
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert_eq!(row.c(), 0, "payload offset must reset to 0 on flush");
    }
}
